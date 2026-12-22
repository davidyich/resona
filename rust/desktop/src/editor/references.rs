use super::Editor;
use crate::style::{Language, Palette};
use gpui::{App, Context, Window};
use resona_library::{
    Library, normalize_topic_text as normalize,
    objects::{default_icon, topic_key, topic_type_key, type_label},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorLink {
    pub entry: String,
    pub topic: Option<String>,
}

pub(crate) type Navigate = Rc<dyn Fn(&EditorLink, &mut Window, &mut App)>;

pub(crate) fn valid_reference(href: &str) -> bool {
    href.strip_prefix("#resona-entry-")
        .or_else(|| href.strip_prefix("#resona-object-"))
        .is_some_and(|id| !id.is_empty() && !id.contains(char::is_whitespace))
}

pub(crate) struct Reference {
    pub target: EditorLink,
    pub title: String,
    pub glyph: &'static [u8],
    pub(super) href: String,
    pub(super) detail: String,
    search: Vec<String>,
    excluded: bool,
}

#[derive(Clone)]
pub struct References {
    pub(super) lang: Language,
    pub(super) palette: Option<Palette>,
    pub(super) items: Rc<[Reference]>,
    index: Rc<HashMap<String, usize>>,
}

impl References {
    pub fn new(
        lib: &Library,
        lang: Language,
        entry_id: Option<&str>,
        excluded_id: Option<&str>,
    ) -> Self {
        let entries = lib.entries();
        let excluded = excluded_id.and_then(|id| {
            entries
                .iter()
                .flat_map(|e| &e.objects)
                .find(|t| t["id"] == id)
                .map(topic_key)
        });
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for entry in entries {
            if entry.extra.get("deleted") == Some(&Value::Bool(true))
                || entry.kind == "dictation"
                || entry.status != "ready"
            {
                continue;
            }
            if entry.extra.get("objectRecord") != Some(&Value::Bool(true)) {
                let (glyph, detail): (&'static [u8], _) = if entry.extra.contains_key("dayKey") {
                    let weekly = entry
                        .extra
                        .get("digestKey")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.starts_with("weekly/"));
                    (
                        include_bytes!("../../art/ClipboardList.svg"),
                        if weekly {
                            lang.t("Итоги недели", "Weekly summary")
                        } else {
                            lang.t("Итоги дня", "Daily summary")
                        },
                    )
                } else if entry.kind == "meeting" {
                    (
                        include_bytes!("../../art/Video.svg"),
                        lang.t("Встреча", "Meeting"),
                    )
                } else {
                    (
                        include_bytes!("../../art/Mic.svg"),
                        lang.t("Голосовая заметка", "Voice note"),
                    )
                };
                items.push(Reference {
                    target: EditorLink {
                        entry: entry.id.clone(),
                        topic: None,
                    },
                    title: entry.title.clone(),
                    detail: detail.into(),
                    href: format!("#resona-entry-{}", entry.id),
                    search: vec![normalize(&entry.title)],
                    glyph,
                    excluded: entry_id == Some(entry.id.as_str()),
                });
            }
            for topic in &entry.objects {
                let (Some(id), Some(title)) = (topic["id"].as_str(), topic["title"].as_str())
                else {
                    continue;
                };
                if !seen.insert(id) {
                    continue;
                }
                let key = topic_type_key(topic);
                let detail = topic["customType"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| type_label(&key, lang == Language::Ru, false));
                let mut search = vec![normalize(title)];
                search.extend(
                    topic["aliases"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(normalize),
                );
                items.push(Reference {
                    target: EditorLink {
                        entry: entry.id.clone(),
                        topic: Some(id.into()),
                    },
                    title: title.into(),
                    detail: detail.into(),
                    href: format!("#resona-object-{id}"),
                    search,
                    glyph: crate::objects::symbol(default_icon(&key)),
                    excluded: excluded.as_ref().is_some_and(|k| topic_key(topic) == *k),
                });
            }
        }
        let index = Rc::new(
            items
                .iter()
                .enumerate()
                .map(|(i, r)| (r.href.clone(), i))
                .collect(),
        );
        Self {
            lang,
            palette: None,
            items: items.into(),
            index,
        }
    }

    pub fn with_palette(mut self, palette: Palette) -> Self {
        self.palette = Some(palette);
        self
    }

    pub(crate) fn resolve(&self, href: &str) -> Option<&Reference> {
        self.items.get(*self.index.get(href)?)
    }

    pub(super) fn find(&self, query: &str) -> Vec<usize> {
        let needle = normalize(query);
        self.items
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                (!r.excluded
                    && (needle.is_empty() || r.search.iter().any(|text| text.contains(&needle))))
                .then_some(i)
            })
            .collect()
    }
}

impl Editor {
    pub(super) fn resolved_links(
        &self,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, &Reference)> {
        let saved = self
            .doc
            .source
            .iter()
            .flat_map(|source| source.reference_links());
        let live = self
            .doc
            .live
            .iter()
            .flat_map(|marks| marks.iter().map(|m| (m.range.clone(), m.href.as_ref())));
        saved.chain(live).filter_map(|(range, href)| {
            if range.is_empty() || self.sensitive {
                return None;
            }
            Some((range, self.refs.as_ref()?.resolve(href)?))
        })
    }

    pub fn references(mut self, refs: References) -> Self {
        self.refs = Some(refs);
        self
    }
    pub fn set_references(&mut self, refs: References, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.reference_popup {
            menu.matches = refs.find(menu.field.read(cx).value());
            menu.active = menu.active.min(menu.matches.len().saturating_sub(1));
        }
        self.refs = Some(refs);
        cx.notify();
    }
    pub fn reference_open(&self) -> bool {
        self.reference_popup.is_some()
    }
    pub fn dismiss_reference(&mut self, cx: &mut Context<Self>) {
        self.reference_popup = None;
        self.reference_dismissed = true;
        cx.notify();
    }
}

pub(super) struct Popup {
    pub(super) owner: gpui::WindowId,
    #[cfg(all(test, windows))]
    pub(super) bounds: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub(super) field: gpui::Entity<Editor>,
    pub(super) query: String,
    pub(super) range: std::ops::Range<usize>,
    pub(super) active: usize,
    pub(super) matches: Vec<usize>,
    pub(super) scroll: gpui::ScrollHandle,
    pub(super) scrollbar: crate::scrollbar::Scrollbar,
    pub(super) _subscription: gpui::Subscription,
}
