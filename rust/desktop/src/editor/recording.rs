//! Recording drafts keep literal text and separate UTF-16 mention ranges.
//! The layout and edit history work in UTF-8 bytes like every other editor.
use super::{Editor, References, buffer::from_utf16};
use gpui::Context;
use serde_json::{Value, json};
use std::{ops::Range, rc::Rc};

pub(super) const MAX_NOTES: usize = 12_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub range: Range<usize>,
    pub href: Rc<str>,
}

pub(super) type Marks = Option<Rc<[Mark]>>;

pub(crate) fn reference_marks(text: &str, mentions: &Value) -> Vec<Mark> {
    fn read(text: &str, values: &[Value]) -> Option<Vec<Mark>> {
        let mut result = Vec::new();
        let mut unit = 0;
        let mut byte = 0;
        for value in values {
            let from = usize::try_from(value["from"].as_u64()?).ok()?;
            let to = usize::try_from(value["to"].as_u64()?).ok()?;
            let href = value["href"].as_str()?;
            if from < unit || from >= to || !super::valid_reference(href) {
                return None;
            }
            let span = from_utf16(&text[byte..], from - unit..to - unit);
            let range = byte + span.start..byte + span.end;
            if text[range.clone()].contains(['\n', '\r'])
                || text[byte..range.start].encode_utf16().count() != from - unit
                || text[range.clone()].encode_utf16().count() != to - from
            {
                return None;
            }
            unit = to;
            byte = range.end;
            result.push(Mark {
                range,
                href: href.into(),
            });
        }
        Some(result)
    }
    mentions
        .as_array()
        .and_then(|values| read(text, values))
        .unwrap_or_default()
}

pub(super) fn shifted(
    marks: &Marks,
    bytes: Range<usize>,
    text: &str,
    add: Option<Mark>,
    inherit: bool,
) -> Marks {
    let before = marks.as_ref()?;
    if before.is_empty() && add.is_none() {
        return marks.clone();
    }
    let mut next = Vec::new();
    let mut push = |m: &Mark, start, end| {
        if start < end {
            next.push(Mark {
                range: start..end,
                href: m.href.clone(),
            });
        }
    };
    for m in before.iter() {
        let r = m.range.clone();
        if r.end <= bytes.start {
            push(m, r.start, r.end);
        } else if r.start >= bytes.end {
            push(
                m,
                r.start - bytes.len() + text.len(),
                r.end - bytes.len() + text.len(),
            );
        } else {
            push(m, r.start, bytes.start);
            if r.start < bytes.start && bytes.end < r.end && inherit {
                let mut start = bytes.start;
                for line in text.split_inclusive(['\n', '\r']) {
                    push(m, start, start + line.trim_end_matches(['\n', '\r']).len());
                    start += line.len();
                }
            }
            if r.end > bytes.end {
                push(
                    m,
                    bytes.start + text.len(),
                    r.end - bytes.len() + text.len(),
                );
            }
        }
    }
    if let Some(mark) = add {
        let index = next.partition_point(|m| m.range.start < mark.range.start);
        next.insert(index, mark);
    }
    next.dedup_by(|later, earlier| {
        if earlier.range.end == later.range.start && earlier.href == later.href {
            earlier.range.end = later.range.end;
            true
        } else {
            false
        }
    });
    Some(next.into())
}

impl Editor {
    #[cfg(test)]
    pub(crate) fn recording_geometry(
        &self,
    ) -> Option<(
        gpui::Bounds<gpui::Pixels>,
        gpui::Bounds<gpui::Pixels>,
        gpui::Point<gpui::Pixels>,
    )> {
        let layout = self.layout.as_ref()?;
        Some((
            layout.viewport_bounds(),
            layout.caret(self.doc.selected.head),
            self.scroll,
        ))
    }

    pub(crate) fn reveal_recording_caret(&mut self, win: &gpui::Window, cx: &mut Context<Self>) {
        self.reveal = true;
        self.reveal_window = Some(win.window_handle().window_id());
        cx.notify();
    }

    pub(crate) fn focus_recording_end(&mut self, win: &mut gpui::Window, cx: &mut Context<Self>) {
        self.focus.focus(win, cx);
        self.move_to(self.doc.text.len(), false, win, cx);
    }

    pub fn recording_disabled(&self, p: crate::style::Palette) -> gpui::Div {
        use gpui::ParentElement;
        if let Some(refs) = &self.refs {
            crate::markdown::recording_preview(
                self.value(),
                &self.recording_mentions(),
                p,
                refs,
                None,
            )
        } else {
            gpui::div().child(self.value().to_owned())
        }
    }

    pub fn recording_notes(mut self, refs: References, mentions: &Value) -> Self {
        self.multiline = true;
        self.doc.live = Some(reference_marks(&self.doc.text, mentions).into());
        self.references(refs)
    }

    pub fn set_recording_notes(&mut self, text: String, mentions: &Value, cx: &mut Context<Self>) {
        let marks = reference_marks(&text, mentions);
        if self.doc.text == text && self.doc.live.as_deref() == Some(marks.as_slice()) {
            return;
        }
        if self.doc.text == text {
            // External changes can replace just the targets. Do not retain undo
            // records containing link ranges from the previous draft.
            let selected = self.doc.selected;
            self.doc = super::buffer::Buffer::new(text, false);
            self.doc.selected = selected;
        } else {
            self.set_value(text, cx);
        }
        self.doc.live = Some(marks.into());
        self.dismiss_reference(cx);
        self.layout = None;
        cx.notify();
    }

    pub fn recording_mentions(&self) -> Value {
        let mut byte = 0;
        let mut unit = 0;
        let mut out = Vec::new();
        for mark in self.doc.live.as_deref().unwrap_or_default() {
            let from = unit + self.doc.text[byte..mark.range.start].encode_utf16().count();
            let to = from + self.doc.text[mark.range.clone()].encode_utf16().count();
            out.push(json!({"from":from,"to":to,"href":&*mark.href}));
            unit = to;
            byte = mark.range.end;
        }
        Value::Array(out)
    }
}
