use super::{Session, State};
use crate::{
    Resona,
    editor::{Editor, EditorEvent, References},
    style::{Language, Palette},
};
use gpui::{prelude::*, *};
use resona_audio::Kind;
use resona_library::{Library, valid_recording_mentions};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, time::Duration};
use uuid::Uuid;

pub(super) fn prefix(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (i, c) in text.char_indices() {
        used += c.len_utf16();
        if used > max {
            return &text[..i];
        }
    }
    text
}

#[derive(Default)]
pub(super) struct Changes {
    title: bool,
    notes: bool,
}

impl Changes {
    pub(super) fn is_empty(&self) -> bool {
        !self.title && !self.notes
    }
}

#[derive(PartialEq)]
pub(super) struct ReferenceKey {
    revision: u64,
    language: Language,
    dark: bool,
    glass: bool,
}

impl ReferenceKey {
    fn new(lib: &Library, language: Language, p: Palette) -> Self {
        Self {
            revision: lib.revision(),
            language,
            dark: p.ink.l > 0.5,
            glass: p.glass,
        }
    }
}

/// Text belongs to the session; each native window keeps its own viewport.
/// Creating handles lazily also supports hidden hosts before they are active.
#[derive(Clone, Default)]
pub(super) struct DraftScroll(Rc<RefCell<Vec<(WindowId, ScrollHandle)>>>);

impl DraftScroll {
    pub(super) fn for_window(&self, win: &Window) -> ScrollHandle {
        let id = win.window_handle().window_id();
        let mut windows = self.0.borrow_mut();
        if let Some((_, scroll)) = windows.iter().find(|(window, _)| *window == id) {
            return scroll.clone();
        }
        let scroll = ScrollHandle::default();
        windows.push((id, scroll.clone()));
        scroll
    }

    fn editor(&self) -> impl Fn(&Window, &App) -> Option<(ScrollHandle, Pixels, Pixels)> + 'static {
        let scroll = self.clone();
        move |win, _| Some((scroll.for_window(win), px(14.), px(14.)))
    }
}

#[derive(IntoElement)]
pub(super) struct DraftViewport {
    pub owner: WeakEntity<Resona>,
    pub title: Entity<Editor>,
    pub notes: Entity<Editor>,
    pub scroll: DraftScroll,
    pub floating: bool,
    pub palette: Palette,
}

impl RenderOnce for DraftViewport {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        let scroll = self.scroll.for_window(win);
        let notes = self.notes.clone();
        div()
            .id("recording-draft-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_full()
                    .child(
                        div()
                            .flex_none()
                            .min_w_0()
                            .min_h(super::recording::RECORDING_CONTROL)
                            .px(px(if self.floating { 8. } else { 0. }))
                            .py(px(5.))
                            .mb(px(4.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(if self.floating { 18. } else { 16. }))
                            .line_height(px(23.))
                            .child(DraftField(self.owner.clone(), self.title, None)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(if self.floating { 8. } else { 0. }))
                            .py(px(5.))
                            .text_size(px(13.))
                            .line_height(px(22.))
                            .on_mouse_down(MouseButton::Left, move |_, win, cx| {
                                // The editor consumes text hits. Only the empty
                                // area below its final row reaches this handler.
                                notes.update(cx, |field, cx| field.focus_recording_end(win, cx));
                                cx.stop_propagation();
                            })
                            .child(DraftField(self.owner, self.notes, Some(self.palette))),
                    ),
            )
    }
}

fn draft(kind: Kind, l: Language, title: Option<&str>, notes: Option<(&str, Value)>) -> Value {
    let mut patch = json!({});
    if let Some(title) = title {
        let clean = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if clean.is_empty() {
            if kind == Kind::Meeting {
                l.t("Встреча", "Meeting")
            } else {
                l.t("Голосовая заметка", "Voice note")
            }
        } else {
            prefix(&clean, 240)
        };
        patch["title"] = name.into();
        patch["titleSource"] = if clean.is_empty() {
            "default"
        } else {
            "manual"
        }
        .into();
    }
    if let Some((text, marks)) = notes {
        let text = prefix(text, 12000);
        patch["recordingNotes"] = text.into();
        patch["recordingMentions"] = if marks.as_array().is_some_and(|v| !v.is_empty())
            && valid_recording_mentions(text, &marks)
        {
            marks
        } else {
            // Clear old ranges in the same write as the plain text.
            Value::Null
        };
    }
    patch
}

fn finish_links(lib: &mut Library, id: &str) -> resona_library::Result<()> {
    let e = lib.get(id).ok_or(resona_library::Error::NotFound)?;
    let urls = resona_assistant::web_links(e.recording_notes.as_deref().unwrap_or_default());
    if urls.is_empty() {
        return Ok(());
    }
    let mut objects = e.objects.clone();
    let mut existing = objects
        .iter()
        .filter_map(|obj| url::Url::parse(obj["url"].as_str()?).ok())
        .collect::<std::collections::HashSet<_>>();
    for url in urls {
        if let Ok(parsed) = url::Url::parse(&url)
            && !existing.insert(parsed)
        {
            continue;
        }
        let bare = url
            .split_once("://")
            .map_or(url.as_str(), |(_, value)| value);
        let title = prefix(bare.strip_suffix('/').unwrap_or(bare), 240);
        objects.push(json!({"id":Uuid::new_v4().to_string(),"type":"link","at":0,"origin":"manual","url":url,"title":title}));
    }
    if objects.len() == e.objects.len() {
        return Ok(());
    }
    lib.update(id, json!({"objects":objects}))
}

impl Session {
    fn flush(&mut self, lib: &mut Library, l: Language, cx: &App) -> resona_library::Result<()> {
        if self.dirty.is_empty() || self.discard {
            return Ok(());
        }
        if lib
            .get(&self.id)
            .is_none_or(|e| e.status != "recording" || e.kind == "dictation")
        {
            return Err(resona_library::Error::Changed);
        }
        let title = self.dirty.title.then(|| self.title.read(cx).value());
        let notes = self.dirty.notes.then(|| {
            let field = self.notes.read(cx);
            (field.value(), field.recording_mentions())
        });
        let revision = lib.revision();
        lib.update(&self.id, draft(self.kind, l, title, notes))?;
        // A local draft write never changes the reference catalog.
        if self.references.revision == revision {
            self.references.revision = lib.revision();
        }
        self.dirty = Changes::default();
        Ok(())
    }
}

impl Resona {
    pub(crate) fn seed_recording_title(&self, entry: &mut resona_library::Entry) {
        if entry.kind == "meeting"
            && let Some(title) = self.calendar_event_title(entry.created_at)
        {
            // Like an imported name, this is neither an AI-replaceable placeholder
            // nor a manual edit that should retain an empty failed recording.
            entry.title = prefix(title.trim(), 240).into();
        } else {
            entry.extra.insert("titleSource".into(), json!("default"));
        }
    }

    pub(crate) fn start_recording_draft(&mut self, id: &str, kind: Kind, cx: &mut Context<Self>) {
        let l = self.lang;
        let lib = &self.profile.library;
        let entry = lib.get(id);
        let name = entry
            .filter(|e| e.extra.get("titleSource").is_none_or(|v| v != "default"))
            .map(|e| e.title.clone())
            .unwrap_or_default();
        let text = entry
            .and_then(|e| e.recording_notes.clone())
            .unwrap_or_default();
        let mentions = entry
            .and_then(|e| e.extra.get("recordingMentions"))
            .unwrap_or(&Value::Null);
        let refs = References::new(lib, l, Some(id), None).with_palette(self.palette);
        let scroll = DraftScroll::default();
        let title = cx.new(|cx| {
            Editor::new(name, l.t("Название", "Title").into(), false, cx)
                .label(l.t("Название записи", "Recording title"))
                .inline(false, Some(240))
                .document_flow_in_window(scroll.editor())
                .document_min_height(px(23.))
        });
        let notes = cx.new(|cx| {
            Editor::new(
                text,
                l.t("Замечания и ссылки…", "Notes and links…").into(),
                true,
                cx,
            )
            .label(l.t("Замечания и ссылки", "Notes and links"))
            .recording_notes(refs, mentions)
            .document_flow_in_window(scroll.editor())
            .document_min_height(px(22.))
        });
        cx.subscribe(&title, Resona::edit_recording).detach();
        cx.subscribe(&notes, Resona::edit_recording).detach();
        self.compact.session = Some(Session {
            id: id.into(),
            kind,
            sample: None,
            awaiting_continue: false,
            mic: [0.; super::METER_SAMPLES],
            system: [0.; super::METER_SAMPLES],
            title,
            notes,
            scroll,
            dirty: Changes::default(),
            references: ReferenceKey::new(lib, l, self.palette),
            scheduled: false,
            confirm: false,
            discard: false,
            attaching: false,
            all_files: false,
            files_focus: cx.focus_handle(),
            attach_focus: cx.focus_handle(),
            more_focus: cx.focus_handle(),
            close_focus: cx.focus_handle().tab_stop(true),
            keep_focus: cx.focus_handle(),
            error: None,
            previews: Default::default(),
            last_removed_angle: None,
            done: None,
        });
    }

    fn refresh_recording_notes(
        &mut self,
        field: &Entity<Editor>,
        p: Palette,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.compact.session.as_mut().filter(|s| &s.notes == field) else {
            return;
        };
        let lib = &self.profile.library;
        let key = ReferenceKey::new(lib, self.lang, p);
        if key == s.references {
            return;
        }
        let l = self.lang;
        if key.language != s.references.language {
            s.title.update(cx, |editor, cx| {
                editor.relabel(
                    l.t("Название записи", "Recording title"),
                    l.t("Название", "Title"),
                    cx,
                );
            });
            s.notes.update(cx, |editor, cx| {
                editor.relabel(
                    l.t("Замечания и ссылки", "Notes and links"),
                    l.t("Замечания и ссылки…", "Notes and links…"),
                    cx,
                );
            });
        }
        let incoming = !s.dirty.notes && key.revision != s.references.revision;
        s.references = key;
        let refs = References::new(lib, l, Some(&s.id), None).with_palette(p);
        s.notes.update(cx, |editor, cx| {
            editor.set_references(refs, cx);
            // Deleting an object may detach its marks from the recording.
            if incoming && let Some(entry) = lib.get(&s.id) {
                let text = entry.recording_notes.clone().unwrap_or_default();
                let marks = entry.extra.get("recordingMentions").unwrap_or(&Value::Null);
                editor.set_recording_notes(text, marks, cx);
            }
        });
    }

    pub(crate) fn leave_recording_window(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &self.compact.session
            && s.notes.read(cx).reference_open()
        {
            s.notes.update(cx, Editor::dismiss_reference);
        }
        self.flush_recording(cx);
    }
}

impl State {
    pub fn defer_finish(
        &mut self,
        id: &str,
        result: resona_audio::Result<bool>,
    ) -> Option<resona_audio::Result<bool>> {
        if let Some(s) = self.session.as_mut().filter(|s| s.id == id && s.attaching) {
            // A late worker completion must not erase a local write failure.
            s.done.get_or_insert(result);
            return None;
        }
        Some(result)
    }

    pub fn finish(
        &mut self,
        id: &str,
        lib: &mut Library,
        l: Language,
        cx: &App,
    ) -> resona_library::Result<bool> {
        if self.session.as_ref().is_none_or(|s| s.id != id) {
            return Ok(false);
        }
        let mut s = self.session.take().unwrap();
        if s.discard {
            return Ok(true);
        }
        s.flush(lib, l, cx)?;
        finish_links(lib, id)?;
        Ok(false)
    }
}

#[derive(IntoElement)]
pub(super) struct DraftField(
    pub WeakEntity<Resona>,
    pub Entity<Editor>,
    pub Option<Palette>,
);

impl RenderOnce for DraftField {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = self.1.focus_handle(cx);
        let owner = self.0;
        if let Some(p) = self.2 {
            let _ = owner.update(cx, |app, cx| {
                if !app.windows.mini_visible()
                    || !app.windows.owns_library(win.window_handle().window_id())
                {
                    app.refresh_recording_notes(&self.1, p, cx);
                }
            });
        }
        win.use_keyed_state(("recording-blur", self.1.entity_id()), cx, |win, cx| {
            let other = owner.clone();
            let field = self.1.clone();
            let focus = cx.on_focus(&handle, win, move |_, win, cx| {
                field.update(cx, |field, cx| field.reveal_recording_caret(win, cx));
            });
            let blur = cx.on_blur(&handle, win, move |_, _, cx| {
                let _ = owner.update(cx, Resona::flush_recording);
            });
            let activation = cx.observe_window_activation(win, move |_, win, cx| {
                if !win.is_window_active() {
                    let _ = other.update(cx, Resona::leave_recording_window);
                }
            });
            (focus, blur, activation)
        });
        self.1
    }
}

impl Resona {
    fn flush_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self
            .compact
            .session
            .as_mut()
            .filter(|s| !s.dirty.is_empty())
        {
            if let Err(e) = s.flush(&mut self.profile.library, self.lang, cx) {
                s.error = Some(e.to_string());
            }
            cx.notify();
        }
    }

    pub(super) fn append_recording_notes(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(s) = self
            .compact
            .session
            .as_ref()
            .filter(|s| !s.confirm && !s.discard && s.done.is_none())
        else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let field = s.notes.clone();
        let mut next = field.read(cx).value().to_owned();
        if !next.is_empty() {
            next.push('\n');
        }
        next.push_str(prefix(text, 12000));
        let next = prefix(&next, 12000);
        if field.read(cx).value() == next {
            return;
        }
        field.update(cx, |field, cx| {
            field.set_recording_notes(next.to_owned(), &field.recording_mentions(), cx)
        });
        self.edit_recording(field, &EditorEvent::Change, cx);
    }

    fn edit_recording(
        &mut self,
        field: Entity<Editor>,
        event: &EditorEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self
            .compact
            .session
            .as_mut()
            .filter(|s| !s.discard && (s.title == field || s.notes == field))
        else {
            return;
        };
        if *event != EditorEvent::Change {
            return;
        }
        let text = field.read(cx).value();
        let capped = prefix(text, if s.title == field { 240 } else { 12000 });
        if text.len() != capped.len() {
            let value = capped.to_owned();
            if s.notes == field {
                field.update(cx, |field, cx| {
                    field.set_recording_notes(value, &field.recording_mentions(), cx)
                });
            } else {
                field.update(cx, |field, cx| field.set_value(value, cx));
            }
        }
        s.dirty.title |= s.title == field;
        s.dirty.notes |= s.notes == field;
        if s.scheduled {
            return;
        }
        s.scheduled = true;
        let id = s.id.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            this.update(cx, |app, cx| {
                if let Some(s) = app.compact.session.as_mut().filter(|s| s.id == id) {
                    s.scheduled = false;
                    app.flush_recording(cx);
                }
            })
        })
        .detach_and_log_err(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Language, draft, finish_links, prefix};
    use resona_library::{Entry, Library};
    use serde_json::{Value, json};

    #[test]
    fn title_only_keeps_marks_and_invalid_or_erased_ranges_are_absent_on_disk() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let entry = Entry::new("note", "Voice note");
        let id = entry.id.clone();
        lib.put(entry)?;
        let text = "🚀\n@Alpha @Travel plan ";
        let marks = json!([{"from":3,"to":9,"href":"#resona-object-alpha"},
                           {"from":10,"to":22,"href":"#resona-entry-plan"}]);
        let tail = format!("{}@Alpha", " ".repeat(11_999));
        for (next, ranges) in [
            ("Plain", json!([])),
            (
                "@Alpha",
                json!([{"from":0,"to":6,"href":"https://example.net"}]),
            ),
            (
                "@Al\npha",
                json!([{"from":0,"to":7,"href":"#resona-object-alpha"}]),
            ),
            (
                tail.as_str(),
                json!([{"from":11999,"to":12005,"href":"#resona-object-alpha"}]),
            ),
        ] {
            lib.update(
                &id,
                draft(Kind::Note, Language::En, None, Some((text, marks.clone()))),
            )?;
            lib.update(
                &id,
                draft(Kind::Note, Language::En, Some("  Updated "), None),
            )?;
            let read = Library::open(dir.path())?;
            let saved = read.get(&id).unwrap();
            assert_eq!(saved.title, "Updated");
            assert_eq!(saved.recording_notes.as_deref(), Some(text));
            assert_eq!(saved.extra.get("recordingMentions"), Some(&marks));
            lib.update(
                &id,
                draft(Kind::Note, Language::En, None, Some((next, ranges))),
            )?;
            let read = Library::open(dir.path())?;
            let saved = read.get(&id).unwrap();
            assert_eq!(saved.recording_notes.as_deref(), Some(prefix(next, 12000)));
            assert!(!saved.extra.contains_key("recordingMentions"));
        }
        Ok(())
    }

    #[test]
    fn bounded_unicode_draft_keeps_title_provenance_and_extracts_links_once() -> anyhow::Result<()>
    {
        assert_eq!(prefix("a🚀b", 2), "a");
        let p = draft(Kind::Note, Language::En, Some(" \n\t "), None);
        assert_eq!(p["title"], "Voice note");
        assert_eq!(p["titleSource"], "default");
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let e = Entry::new("meeting", "Meeting");
        let id = e.id.clone();
        lib.put(e)?;
        let text =
            "(https://example.org/A?q=1). https://example.org/A?q=1 https://user:pass@example.org";
        lib.update(
            &id,
            draft(
                Kind::Meeting,
                Language::En,
                Some("  Launch\n  notes "),
                Some((text, Value::Null)),
            ),
        )?;
        finish_links(&mut lib, &id)?;
        finish_links(&mut lib, &id)?;
        let saved = lib.get(&id).unwrap();
        assert_eq!(saved.title, "Launch notes");
        assert_eq!(saved.extra["titleSource"], "manual");
        assert_eq!(saved.objects.len(), 1);
        assert_eq!(saved.objects[0]["url"], "https://example.org/A?q=1");
        Ok(())
    }
}
