use super::*;
use resona_library::objects::pending_suggestions;
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
#[cfg(all(test, windows))]
pub(super) mod render_test;
mod view;

#[derive(Default)]
pub(super) struct Review {
    entry: String,
    revision: i64,
    catalog: u64,
    pub(super) rows: Vec<Value>,
    pub(super) recording: form::recording::Catalog,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    focus: Vec<FocusHandle>,
    filter: String,
    choosing: bool,
    cursor: crate::picker::Cursor,
    rejecting: bool,
    error: Option<String>,
    anchor: Option<usize>,
    drag: Option<Drag>,
    scroll: ScrollHandle,
    bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
}

struct Drag {
    start: usize,
    checked: bool,
    initial: BTreeSet<usize>,
}

impl Review {
    fn choose(&mut self, filter: String) {
        self.filter = filter;
        self.choosing = false;
        self.selected.clear();
        self.anchor = None;
        self.drag = None;
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, topic)| self.filter.is_empty() || topic_type_key(topic) == self.filter)
            .map(|(i, _)| i)
            .collect();
    }
    fn all_visible(&self) -> bool {
        !self.visible.is_empty() && self.visible.iter().all(|i| self.selected.contains(i))
    }
    fn toggle_all(&mut self) {
        if self.rejecting {
            return;
        }
        self.selected = if self.all_visible() {
            BTreeSet::new()
        } else {
            self.visible.iter().copied().collect()
        };
        self.anchor = None;
        self.drag = None;
    }
    fn start(&mut self, index: usize, shift: bool, mouse: bool) {
        if self.rejecting || index >= self.visible.len() {
            return;
        }
        let start = if shift {
            self.anchor.unwrap_or(index)
        } else {
            index
        };
        self.drag = Some(Drag {
            start,
            checked: !self.selected.contains(&self.visible[index]),
            initial: self.selected.clone(),
        });
        self.range(index);
        self.anchor = Some(index);
        if !mouse {
            self.drag = None;
        }
    }
    fn range(&mut self, index: usize) {
        let Some(drag) = &self.drag else { return };
        if index >= self.visible.len() {
            return;
        }
        self.selected.clone_from(&drag.initial);
        for &i in &self.visible[drag.start.min(index)..=drag.start.max(index)] {
            if drag.checked {
                self.selected.insert(i);
            } else {
                self.selected.remove(&i);
            }
        }
    }
    fn travel(&mut self, event: &MouseMoveEvent) {
        if self.drag.is_none() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let y = event.position.y;
        let area = self.scroll.bounds();
        let delta = if y < area.top() + px(32.) {
            18.
        } else if y > area.bottom() - px(32. + crate::dock::END) {
            -18.
        } else {
            0.
        };
        if delta != 0. {
            let mut offset = self.scroll.offset();
            offset.y = (offset.y + px(delta)).clamp(-self.scroll.max_offset().y, px(0.));
            self.scroll.set_offset(offset);
        }
        let index = self
            .bounds
            .borrow()
            .iter()
            .position(|b| y >= b.top() && y <= b.bottom());
        if let Some(i) = index {
            self.range(i);
        }
    }
    fn label(&self, l: Language) -> &'static str {
        let linked = self
            .selected
            .iter()
            .filter(|&&i| self.rows[i]["existingId"].is_string())
            .count();
        if linked == 0 {
            l.t("Добавить", "Add")
        } else if linked == self.selected.len() {
            l.t("Связать", "Link")
        } else {
            l.t("Применить", "Apply")
        }
    }
}

impl Resona {
    pub fn refresh_review(&mut self, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        let state = &mut self.objects.review;
        let Some(e) = self
            .current
            .as_deref()
            .filter(|_| self.tab == Tab::Tasks)
            .and_then(|id| lib.get(id))
        else {
            if !state.entry.is_empty() {
                *state = Review::default();
            }
            return;
        };
        let same = state.entry == e.id;
        if same && state.catalog == lib.revision() && state.revision == e.updated_at {
            return;
        }
        let rows = pending_suggestions(lib, e);
        let same_list = same
            && state
                .rows
                .iter()
                .map(|t| &t["id"])
                .eq(rows.iter().map(|t| &t["id"]));
        if !same_list {
            let scroll = if same {
                state.scroll.clone()
            } else {
                ScrollHandle::new()
            };
            *state = Review {
                entry: e.id.clone(),
                focus: rows
                    .iter()
                    .map(|_| cx.focus_handle().tab_index(0).tab_stop(true))
                    .collect(),
                visible: (0..rows.len()).collect(),
                scroll,
                ..Default::default()
            };
        }
        state.rows = rows;
        state.recording = form::recording::Catalog::load(lib, e);
        state.revision = e.updated_at;
        state.catalog = lib.revision();
        if same_list
            && !state.filter.is_empty()
            && !state.rows.iter().any(|t| topic_type_key(t) == state.filter)
        {
            state.choose(String::new());
        }
    }

    pub fn review_scroll(&self) -> &ScrollHandle {
        &self.objects.review.scroll
    }

    fn pending_count(&self, e: &Entry) -> usize {
        let p = self.profile.library.settings();
        if e.kind == "dictation" || p["objectMode"] == "off" {
            return 0;
        }
        list(extra(e, "suggestions"))
            .iter()
            .filter(|item| topic_enabled(p, item))
            .count()
    }

    fn review_unsaved(&self) -> bool {
        self.inline.is_some()
            || self.editing.is_some()
            || self.pending_note.is_some()
            || self
                .current
                .as_deref()
                .is_some_and(|id| self.chat.drafts.contains(id))
    }

    fn review_locked(&self) -> bool {
        let review = &self.objects.review;
        self.tab != Tab::Tasks
            || self.current.as_deref() != Some(&review.entry)
            || self.review_unsaved()
            || self.is_analyzing(&review.entry)
            || !self.profile.library.is_writable()
            || self.profile.library.get(&review.entry).is_none_or(|entry| {
                matches!(
                    entry.status.as_str(),
                    "recording" | "processing" | "importing"
                )
            })
    }

    fn review_submit(&mut self, reject: bool, cx: &mut Context<Self>) {
        if self.review_locked() {
            return;
        }
        let state = &mut self.objects.review;
        if state.selected.is_empty() || state.rejecting && !reject {
            return;
        }
        state.choosing = false;
        state.drag = None;
        if reject && !state.rejecting {
            state.rejecting = true;
            cx.notify();
            return;
        }
        let ids = state
            .selected
            .iter()
            .map(|&i| string(&state.rows[i]["id"]))
            .collect::<Vec<_>>();
        let (yes, no): (&[&str], &[&str]) = if reject { (&[], &ids) } else { (&ids, &[]) };
        let lib = &mut self.profile.library;
        if let Err(error) = lib.review_objects(&state.entry, state.revision, yes, no) {
            state.error = Some(match error {
                resona_library::Error::Changed => self
                    .lang
                    .t(
                        "Список изменился. Откройте предложения ещё раз.",
                        "Suggestions changed. Please reopen them.",
                    )
                    .into(),
                _ => error.to_string(),
            });
        } else {
            state.error = None;
            state.selected.clear();
            state.rejecting = false;
            state.anchor = None;
            self.refresh_review(cx);
        }
        cx.notify();
    }
}
