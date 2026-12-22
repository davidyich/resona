use crate::{
    Coverage, Error, Locale, Message, Reference, Result, Source, len, list, mentions::eligible,
    prefix, string,
};
use regex::Regex;
use resona_cli::LibraryIndex;
use resona_library::{Entry, Library};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub const MAX_REFERENCES: usize = 64;
pub(crate) const QUERY_LIMIT: usize = 24;
const SOURCE_BUDGET: usize = 8000;
const CONTEXT_BUDGET: usize = 96000;

#[derive(Clone, Copy)]
pub(crate) struct Visibility {
    pub tasks: bool,
    pub objects: bool,
}
impl Visibility {
    pub fn from_settings(p: &Value) -> Self {
        Self {
            tasks: p["showTasks"] != false,
            objects: p["showObjects"] == true,
        }
    }
    pub fn allows(&self, kind: &str) -> bool {
        match kind {
            "link" | "file" => true,
            "task" => self.tasks,
            _ => self.objects,
        }
    }
}
impl Source {
    pub fn label(&self) -> &str {
        self.object_title
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.title)
    }
    pub fn href(&self) -> String {
        match &self.object_id {
            Some(id) => format!("#resona-object-{id}"),
            None => format!("#resona-entry-{}", self.id),
        }
    }
}

impl Reference {
    pub fn entry(id: &str) -> Self {
        Self {
            entry_id: id.into(),
            topic_id: None,
        }
    }
    pub fn object(id: &str, object_id: &str) -> Self {
        Self {
            entry_id: id.into(),
            topic_id: Some(object_id.into()),
        }
    }
}
#[derive(Serialize)]
pub struct Context {
    pub sources: Vec<Source>,
    pub coverage: Coverage,
}

pub(crate) fn resolve_query(
    entries: &[&Entry],
    visibility: Visibility,
    question: &str,
    history: &[Message],
    creation: bool,
) -> Vec<Reference> {
    let ready = entries
        .iter()
        .copied()
        .filter(|e| eligible(e))
        .collect::<Vec<_>>();
    let index = LibraryIndex::from_entries(&ready);
    let search = |s, limit| index.search_context(s, visibility.tasks, visibility.objects, limit, 1);
    let mut hits = if creation {
        question
            .split(['\n', '.', ';'])
            .filter(|part| part.chars().any(char::is_alphanumeric))
            .take(12)
            .flat_map(|part| search(part, 3))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    hits.extend(search(question, QUERY_LIMIT));
    if hits.is_empty()
        && !creation
        && len(question) < 100
        && let Some(previous) = history.iter().rev().find(|m| m.role == "user")
    {
        hits = search(&previous.content, QUERY_LIMIT);
    }
    let mut seen = HashSet::new();
    hits.into_iter()
        .map(|h| Reference {
            entry_id: h.id,
            topic_id: h.object_id,
        })
        .filter(|r| seen.insert(r.clone()))
        .take(QUERY_LIMIT)
        .collect()
}

pub fn context(
    lib: &Library,
    references: &[Reference],
    question: &str,
    follow_links: bool,
) -> Result<Context> {
    Catalog::new(
        lib,
        &lib.entries(),
        Visibility::from_settings(lib.settings()),
    )
    .collect(references, question, follow_links)
}

pub(crate) struct Catalog<'a> {
    lib: &'a Library,
    entries: HashMap<&'a str, &'a Entry>,
    objects: HashMap<&'a str, Reference>,
    visibility: Visibility,
}
impl<'a> Catalog<'a> {
    pub fn new(lib: &'a Library, entries: &[&'a Entry], visibility: Visibility) -> Self {
        let mut result = Self {
            lib,
            entries: HashMap::new(),
            objects: HashMap::new(),
            visibility,
        };
        for &e in entries {
            if !eligible(e) {
                continue;
            }
            result.entries.insert(&e.id, e);
            for o in &e.objects {
                if visibility.allows(string(&o["type"])) {
                    let id = string(&o["id"]);
                    result.objects.insert(id, Reference::object(&e.id, id));
                }
            }
        }
        result
    }
    fn resolve(&self, r: &Reference) -> Option<(&'a Entry, Option<&'a Value>)> {
        let &entry = self.entries.get(r.entry_id.as_str())?;
        let object = match &r.topic_id {
            None if entry.extra.get("objectRecord").is_some_and(|v| v == true) => return None,
            None => None,
            Some(id) => Some(
                entry
                    .objects
                    .iter()
                    .find(|o| o["id"] == *id && self.visibility.allows(string(&o["type"])))?,
            ),
        };
        Some((entry, object))
    }
    fn read_text(&self, id: &str, file: &Value) -> Option<String> {
        if !crate::mentions::supports_context_text(file) {
            return None;
        }
        let bytes = self
            .lib
            .attachment(id, file["id"].as_str()?, false)
            .ok()??;
        if bytes.len() > 1024 * 1024 {
            return None;
        }
        let text = std::str::from_utf8(&bytes).ok()?;
        Some(text.strip_prefix('\u{feff}').unwrap_or(text).to_owned())
    }
    fn object_body(
        &self,
        e: &Entry,
        o: &Value,
        coverage: &mut Coverage,
        links: &mut Vec<Reference>,
    ) -> String {
        let file = &o["file"];
        let mut text = String::new();
        if file.is_object() {
            match self.read_text(&e.id, file) {
                Some(data) => text = data,
                None => coverage.unreadable_sources += 1,
            }
        }
        let name = file["name"].as_str().unwrap_or_else(|| string(&o["title"]));
        let mut parts = vec![name];
        for field in ["customType", "description", "url", "assignee", "noteQuote"] {
            parts.push(string(&o[field]));
        }
        for item in list(&o["evidence"]) {
            parts.push(string(&item["quote"]));
        }
        parts.push(&text);
        for id in list(&o["related"]) {
            if let Some(r) = self.objects.get(string(id)) {
                links.push(r.clone())
            }
        }
        parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn recording_body(&self, e: &Entry, question: &str, links: &mut Vec<Reference>) -> String {
        let mut body = [e.notes.as_str(), e.recording_notes.as_deref().unwrap_or("")]
            .into_iter()
            .chain(e.segments.iter().map(|s| s.text.as_str()))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if len(&body) > SOURCE_BUDGET {
            let excerpts =
                LibraryIndex::from_entries(&[e]).search_context(question, false, false, 3, 3);
            body = std::iter::once(prefix(&e.notes, 2000))
                .chain(excerpts.into_iter().map(|hit| hit.snippet))
                .chain([body])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let Some(ids) = e.extra.get("summarySources") {
            links.extend(
                list(ids)
                    .iter()
                    .filter_map(Value::as_str)
                    .map(Reference::entry),
            );
        }
        for topic in &e.objects {
            if self.visibility.allows(string(&topic["type"])) {
                links.push(Reference::object(&e.id, string(&topic["id"])));
            }
        }
        if let Some(ids) = e.extra.get("objectLinks") {
            for item in list(ids) {
                if let Some(r) = self.objects.get(string(&item["topicId"])) {
                    links.push(r.clone())
                }
            }
        }
        body
    }

    pub fn collect(
        &self,
        references: &[Reference],
        question: &str,
        follow_links: bool,
    ) -> Result<Context> {
        static LINK: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"#resona-(entry|object)-([A-Za-z0-9_-]+)").unwrap());
        let unavailable = || -> Error {
            Locale::from_settings(self.lib.settings()).error(
                "Выбранный источник недоступен. Выберите его заново.",
                "A selected source is unavailable. Select it again.",
            )
        };
        if references.len() > MAX_REFERENCES {
            return Err(unavailable());
        }
        let mut seen = HashSet::new();
        let mut queue = Vec::new();
        for r in references {
            if !seen.insert(r.clone()) || self.resolve(r).is_none() {
                return Err(unavailable());
            }
            queue.push(r.clone())
        }
        let mut coverage = Coverage::default();
        let mut sources = vec![];
        while sources.len() < queue.len() {
            let (entry, o) = self
                .resolve(&queue[sources.len()])
                .ok_or_else(unavailable)?;
            let mut links = vec![];
            let mut body = match o {
                Some(object) => self.object_body(entry, object, &mut coverage, &mut links),
                None => self.recording_body(entry, question, &mut links),
            };
            if follow_links {
                for m in LINK.captures_iter(&body) {
                    if &m[1] == "entry" {
                        links.push(Reference::entry(&m[2]))
                    } else if let Some(r) = self.objects.get(&m[2]) {
                        links.push(r.clone())
                    }
                }
                for link in links {
                    if !seen.insert(link.clone()) {
                        continue;
                    }
                    if self.resolve(&link).is_none() {
                        coverage.unreadable_sources += 1
                    } else if queue.len() == MAX_REFERENCES {
                        coverage.omitted_sources += 1
                    } else {
                        queue.push(link)
                    }
                }
            }
            if body.is_empty() {
                body = entry.title.clone()
            }
            if len(&body) > SOURCE_BUDGET {
                coverage.truncated = true;
                body = prefix(&body, SOURCE_BUDGET)
            }
            let field = |key: &str| o.and_then(|v| v[key].as_str()).map(str::to_owned);
            sources.push(Source {
                id: entry.id.clone(),
                kind: entry.kind.clone(),
                title: prefix(&entry.title, 240),
                object_id: field("id"),
                object_title: field("title"),
                object_type: field("type"),
                snippet: body,
            });
        }
        let limit = SOURCE_BUDGET.min(CONTEXT_BUDGET / sources.len().max(1));
        coverage.truncated |= coverage.omitted_sources > 0;
        for source in &mut sources {
            if len(&source.snippet) > limit {
                coverage.truncated = true;
                source.snippet = prefix(&source.snippet, limit)
            }
        }
        Ok(Context { sources, coverage })
    }
}
