use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    player::time,
    recordings::preview,
    transcript,
};
use gpui::{prelude::*, *};
use resona_library::Entry;
use serde_json::{Value, json};
use std::ops::Range;
#[cfg(all(test, windows))]
mod render_test;
#[cfg(test)]
mod tests;

const DESCRIPTION_LIMIT: usize = 280;

#[derive(Clone, PartialEq, Eq)]
pub enum Field {
    Title,
    Description,
    Speech(Range<usize>),
}

pub struct Draft {
    id: String,
    revision: i64,
    field: Field,
    original: String,
    description_was_explicit: bool,
    editor: Entity<Editor>,
    trigger: Option<FocusHandle>,
    failure: Option<String>,
    _blur: Subscription,
}

fn editable_status(entry: &Entry) -> bool {
    !matches!(
        entry.status.as_str(),
        "recording" | "processing" | "importing"
    )
}

fn text_space(c: char) -> bool {
    // Match the whitespace accepted by the recording editor in Electron.
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

impl Field {
    fn original(&self, e: &Entry) -> String {
        match self {
            Self::Title => e.title.clone(),
            Self::Description => preview(e),
            Self::Speech(rows) => e.segments[rows.clone()]
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    fn patch(&self, e: &Entry, original: &str, value: &str) -> Option<Value> {
        if original == value {
            return None;
        }
        match self {
            Self::Title => {
                let title = value.trim_matches(text_space);
                (!title.is_empty() && title != original)
                    .then(|| json!({"title":title,"titleSource":"manual"}))
            }
            Self::Description => {
                let mut units = 0;
                let description = value
                    .split(text_space)
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take_while(|c| {
                        units += c.len_utf16();
                        units <= DESCRIPTION_LIMIT
                    })
                    .collect::<String>();
                (description != original)
                    .then(|| json!({"description":description,"descriptionSource":"manual"}))
            }
            Self::Speech(rows) => {
                let mut segments = e.segments.clone();
                transcript::edit(segments.get_mut(rows.clone())?, value);
                (segments != e.segments).then(|| json!({"segments":segments}))
            }
        }
    }
}

impl Resona {
    fn start_inline(
        &mut self,
        field: Field,
        trigger: Option<FocusHandle>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.commit_inline(cx) {
            return;
        }
        let Some(e) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        else {
            return;
        };
        if !self.can_edit_inline(e, &field) {
            return;
        }
        if let Field::Speech(rows) = &field
            && (rows.is_empty() || e.segments.get(rows.clone()).is_none())
        {
            return;
        }
        let l = self.lang;
        let label = match &field {
            Field::Title => l.t("Название записи", "Recording title").to_string(),
            Field::Description => l.t("Краткое описание", "Short description").to_string(),
            Field::Speech(rows) => format!(
                "{} · {}",
                l.t("Текст реплики", "Segment text"),
                time(e.segments[rows.start].start)
            ),
        };
        let original = field.original(e);
        let editor = cx.new(|cx| {
            let text = Editor::new(original.clone(), String::new(), false, cx)
                .label(label)
                .inline(
                    field != Field::Title,
                    (field == Field::Description).then_some(DESCRIPTION_LIMIT),
                );
            if field == Field::Title {
                text.selected_all()
            } else {
                text
            }
        });
        let focus = editor.focus_handle(cx);
        let token = editor.entity_id();
        let blur = cx.on_blur(&focus, win, move |app, win, cx| {
            if app
                .inline
                .as_ref()
                .is_some_and(|d| d.editor.entity_id() == token)
                && !app.commit_inline(cx)
                && let Some(draft) = &app.inline
            {
                draft.editor.focus_handle(cx).focus(win, cx);
            }
        });
        cx.subscribe_in(&editor, win, move |app, _, event, win, cx| {
            let Some(draft) = app
                .inline
                .as_ref()
                .filter(|d| d.editor.entity_id() == token)
            else {
                return;
            };
            let restore = draft.trigger.clone().unwrap_or_else(|| app.focus.clone());
            match event {
                EditorEvent::Submit => {
                    if !app.commit_inline(cx) {
                        return;
                    }
                }
                EditorEvent::Escape => {
                    if draft.failure.is_some() && app.error == draft.failure {
                        app.error = None;
                    }
                    app.inline = None;
                }
                EditorEvent::Change => return,
            }
            restore.focus(win, cx);
            cx.notify();
        })
        .detach();
        self.inline = Some(Draft {
            id: e.id.clone(),
            revision: e.updated_at,
            field,
            original,
            description_was_explicit: e.description.is_some(),
            editor,
            trigger,
            failure: None,
            _blur: blur,
        });
        focus.focus(win, cx);
        cx.notify();
    }

    pub fn commit_inline(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut draft) = self.inline.take() else {
            return true;
        };
        let l = self.lang;
        let conflict = || {
            l.t(
                "Запись изменилась. Скопируйте черновик перед закрытием.",
                "The recording changed. Copy your draft before closing.",
            )
            .to_owned()
        };
        let value = draft.editor.read(cx).value();
        let lib = &mut self.profile.library;
        let result = (|| {
            if value == draft.original {
                return Ok(());
            }
            let entry = lib.get(&draft.id).ok_or_else(conflict)?;
            // Transcript ranges are tied to the revision that produced them.
            if matches!(draft.field, Field::Speech(_)) && entry.updated_at != draft.revision {
                return Err(conflict());
            }
            let Some(patch) = draft.field.patch(entry, &draft.original, value) else {
                return Ok(());
            };
            let changed = match draft.field {
                Field::Title => entry.title != draft.original,
                Field::Description => {
                    entry.description.is_some() != draft.description_was_explicit
                        || preview(entry) != draft.original
                }
                Field::Speech(_) => false,
            };
            if changed || !editable_status(entry) {
                return Err(conflict());
            }
            lib.update(&draft.id, patch).map_err(|e| e.to_string())
        })();
        cx.notify();
        if let Err(message) = result {
            draft.failure = Some(message.clone());
            self.error = Some(message);
            self.current = Some(draft.id.clone());
            self.inline = Some(draft);
            false
        } else {
            if draft.failure.is_some() && self.error == draft.failure {
                self.error = None;
            }
            true
        }
    }

    fn can_edit_inline(&self, entry: &Entry, field: &Field) -> bool {
        self.profile.library.is_writable()
            && editable_status(entry)
            && (*field != Field::Description || !self.is_analyzing(&entry.id))
    }

    pub fn inline_text(&self, e: &Entry, field: Field, value: String, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let (id, label) = match &field {
            Field::Title => (
                ("title", 0),
                l.t("Изменить название", "Edit title").to_owned(),
            ),
            Field::Description => (
                ("description", 0),
                l.t("Изменить краткое описание", "Edit short description")
                    .to_owned(),
            ),
            Field::Speech(rows) => (
                ("paragraph", rows.start),
                format!(
                    "{} · {}",
                    l.t("Текст реплики", "Segment text"),
                    time(e.segments[rows.start].start)
                ),
            ),
        };
        let title = field == Field::Title;
        let description = field == Field::Description;
        let wrapper = div()
            .w_full()
            .min_w_0()
            .when(title, |el| {
                el.mt(px(10.))
                    .text_size(px(34.))
                    .line_height(px(42.))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(description, |el| {
                el.mt(px(8.)).py(px(3.)).text_color(p.muted)
            });
        let text = div().id(id).w_full().min_w_0().pr(px(2.));
        if let Some(draft) = &self.inline
            && draft.id == e.id
            && draft.field == field
        {
            return wrapper.text_color(p.ink).child(
                text.tab_index(0)
                    .tab_stop(false)
                    .child(draft.editor.clone()),
            );
        }
        let value = if description && value.is_empty() {
            l.t("Добавить описание", "Add description").into()
        } else {
            value
        };
        wrapper.child(
            text.child(value)
                .when(self.can_edit_inline(e, &field), |el| {
                    el.role(Role::Button)
                        .aria_label(label)
                        .tab_index(0)
                        .cursor(CursorStyle::IBeam)
                        .when(title, |el| el.hover(|s| s.text_color(p.muted)))
                        .focus_visible(|s| s.underline().text_decoration_color(p.accent))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            let trigger = win.focused(cx);
                            app.start_inline(field.clone(), trigger, win, cx);
                        }))
                }),
        )
    }
}
