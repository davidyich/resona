use indexmap::IndexMap;
use regex::Regex;
use resona_library::{Entry, Library};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::LazyLock,
};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub snippet: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_ms"
    )]
    pub at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_title: Option<String>,
    pub field: &'static str,
    // The renderer needs valid UTF-8. Retain the split code units separately
    // so the local CLI can still return the exact JSON.stringify result.
    #[serde(skip)]
    pub(crate) title_cut: Cut,
    #[serde(skip)]
    pub(crate) snippet_cut: Cut,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cut {
    pub first: u16,
    pub last: u16,
}

impl Cut {
    fn from_units(units: &[u16]) -> Self {
        Self {
            first: units
                .first()
                .copied()
                .filter(|c| (0xdc00..=0xdfff).contains(c))
                .unwrap_or_default(),
            last: units
                .last()
                .copied()
                .filter(|c| (0xd800..=0xdbff).contains(c))
                .unwrap_or_default(),
        }
    }
}
fn serialize_ms<S: serde::Serializer>(value: &Option<f64>, out: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(n) if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 => {
            out.serialize_i64(*n as i64)
        }
        Some(n) => out.serialize_f64(*n),
        None => out.serialize_none(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Visibility {
    pub dictations: bool,
    tasks: bool,
    objects: bool,
}

impl Visibility {
    pub fn from_library(lib: &Library) -> Self {
        let p = lib.settings();
        Self {
            dictations: p["showDictations"] != false,
            tasks: p["showTasks"] != false,
            objects: p["showObjects"] == true,
        }
    }
    pub fn topic(self, kind: &str) -> bool {
        match kind {
            "file" | "link" => true,
            "task" => self.tasks,
            _ => self.objects,
        }
    }
}

#[derive(Default)]
pub struct LibraryIndex {
    source: Option<(PathBuf, u64)>,
    chunks: Vec<SearchHit>,
    terms: BTreeMap<String, Posting>,
    count: usize,
}

struct Posting {
    order: usize,
    ids: Vec<usize>,
}

fn tokens(text: &str) -> Vec<String> {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+").expect("Unicode word pattern"));
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?:иями|ами|ого|ему|ому|ыми|ими|ий|ый|ая|ое|ые|ов|ев|ам|ям|ах|ях|ей|ом|ем|ой|ую|юю|ing|ed|es|s)$").expect("search suffixes")
    });
    static STOP: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        "и в во на с со к по за для из у о об а но это как что где когда кто the a an of to in on for is are was were and or what where when who please пожалуйста".split_whitespace().collect()
    });
    let normalized = text
        .nfkc()
        .collect::<String>()
        .to_lowercase()
        .replace('ё', "е");
    let mut seen = HashSet::new();
    WORD.find_iter(&normalized)
        .map(|m| m.as_str())
        .filter(|w| !STOP.contains(w))
        .map(|w| {
            if w.encode_utf16().count() < 5 {
                w
            } else {
                SUFFIX.find(w).map_or(w, |m| &w[..m.start()])
            }
        })
        .filter(|s| seen.insert(*s))
        .map(str::to_owned)
        .collect()
}

fn prefix(s: &str, limit: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(limit).collect::<Vec<_>>())
}

impl LibraryIndex {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn append(&mut self, hit: SearchHit, text: &str) {
        let units = text
            .split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .collect::<Vec<_>>();
        for start in (0..units.len()).step_by(680) {
            let end = (start + 800).min(units.len());
            let snippet = String::from_utf16_lossy(&units[start..end]);
            for term in tokens(&snippet) {
                let order = self.terms.len();
                let posting = self
                    .terms
                    .entry(term)
                    .or_insert_with(|| Posting { order, ids: vec![] });
                posting.ids.push(self.chunks.len());
            }
            self.chunks.push(SearchHit {
                snippet,
                snippet_cut: Cut::from_units(&units[start..end]),
                ..hit.clone()
            });
            if end == units.len() {
                break;
            }
        }
    }

    fn add(&mut self, e: &Entry) {
        let title: Vec<_> = e.title.encode_utf16().take(240).collect();
        let hit = SearchHit {
            id: e.id.clone(),
            title: String::from_utf16_lossy(&title),
            title_cut: Cut::from_units(&title),
            snippet_cut: Cut::default(),
            kind: e.kind.clone(),
            object_type: None,
            object_title: None,
            object_id: None,
            snippet: String::new(),
            field: "notes",
            at: None,
        };
        if !e.extra.get("objectRecord").is_some_and(|v| v == true) {
            for (field, text) in [
                ("notes", Some(e.notes.as_str())),
                ("description", e.description.as_deref()),
                ("recordingNotes", e.recording_notes.as_deref()),
            ] {
                if let Some(text) = text {
                    self.append(
                        SearchHit {
                            field,
                            ..hit.clone()
                        },
                        text,
                    );
                }
            }
            let mut passage = String::new();
            let mut size = 0;
            let mut speech = SearchHit {
                field: "transcript",
                ..hit.clone()
            };
            for s in &e.segments {
                let length = s.text.encode_utf16().count();
                if !passage.is_empty() && size + length > 780 {
                    self.append(speech.clone(), &passage);
                    passage.clear();
                    size = 0;
                }
                if passage.is_empty() {
                    speech.at = Some(s.start);
                } else {
                    passage.push(' ');
                    size += 1;
                }
                passage.push_str(&s.text);
                size += length;
            }
            self.append(speech, &passage);
            self.append(
                SearchHit {
                    field: "title",
                    ..hit.clone()
                },
                &e.title,
            );
        }
        for topic in &e.objects {
            let text = [
                &topic["title"],
                &topic["file"]["name"],
                &topic["url"],
                &topic["aliases"],
                &topic["description"],
                &topic["assignee"],
                &topic["tags"],
            ]
            .into_iter()
            .flat_map(|v| {
                v.as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(std::slice::from_ref(v))
            })
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
            let at = if topic["noteQuote"].as_str().is_some_and(|s| !s.is_empty())
                || topic["file"].is_object()
                || topic["url"].is_string()
            {
                None
            } else {
                topic["at"].as_f64()
            };
            self.append(
                SearchHit {
                    field: "object",
                    object_type: topic["type"].as_str().map(str::to_owned),
                    object_id: topic["id"].as_str().map(str::to_owned),
                    object_title: topic["title"].as_str().map(str::to_owned),
                    at,
                    ..hit.clone()
                },
                &text,
            );
        }
    }

    pub(crate) fn update(&mut self, library: &Library) -> bool {
        if self
            .source
            .as_ref()
            .is_some_and(|(path, rev)| path == library.root() && *rev == library.revision())
        {
            return false;
        }
        self.clear();
        let entries = library.entries();
        self.count = entries.len();
        for entry in entries {
            self.add(entry);
        }
        self.source = Some((library.root().to_path_buf(), library.revision()));
        true
    }

    pub fn search(
        &mut self,
        library: &Library,
        query: &str,
        limit: usize,
        per_entry: usize,
    ) -> Vec<SearchHit> {
        self.update(library);
        self.query(Visibility::from_library(library), query, limit, per_entry)
    }

    /// Assistant retrieval runs over a ready-only snapshot. Keep the existing
    /// index independent of the CLI snapshot, which also includes drafts.
    pub fn from_entries(entries: &[&Entry]) -> Self {
        let mut index = Self {
            count: entries.len(),
            ..Self::default()
        };
        for entry in entries {
            index.add(entry);
        }
        index
    }

    pub fn search_context(
        &self,
        query: &str,
        tasks: bool,
        objects: bool,
        limit: usize,
        per_entry: usize,
    ) -> Vec<SearchHit> {
        self.search_visible(query, false, tasks, objects, limit, per_entry)
    }

    pub fn search_visible(
        &self,
        query: &str,
        dictations: bool,
        tasks: bool,
        objects: bool,
        limit: usize,
        per_entry: usize,
    ) -> Vec<SearchHit> {
        self.query(
            Visibility {
                dictations,
                tasks,
                objects,
            },
            query,
            limit,
            per_entry,
        )
    }

    pub(crate) fn query(
        &self,
        visibility: Visibility,
        query: &str,
        limit: usize,
        per_entry: usize,
    ) -> Vec<SearchHit> {
        if limit == 0 || per_entry == 0 {
            return vec![];
        }
        let terms = tokens(&prefix(query, 2000));
        if terms.is_empty() {
            return vec![];
        }
        let mut scores = vec![0.0_f64; self.chunks.len()];
        let mut order = Vec::new();
        for term in terms.into_iter().take(40) {
            let mut matches: Vec<usize> = self
                .terms
                .get(&term)
                .map(|p| p.ids.clone())
                .unwrap_or_default();
            if term.encode_utf16().count() >= 2 {
                // Preserve Map insertion order for prefix ties without scanning
                // the entire vocabulary for each keystroke.
                let mut partial = Vec::new();
                for (key, posting) in self.terms.range(term.clone()..) {
                    if !key.starts_with(&term) {
                        break;
                    }
                    if *key != term {
                        partial.push(posting);
                    }
                }
                partial.sort_unstable_by_key(|p| p.order);
                for posting in partial {
                    matches.extend(&posting.ids);
                }
            }
            let mut seen = HashSet::new();
            matches.retain(|i| seen.insert(*i));
            if matches.is_empty() {
                continue;
            }
            let weight = 1. + (1. + self.count as f64 / matches.len() as f64).ln();
            for i in matches {
                if scores[i] == 0. {
                    order.push(i);
                }
                scores[i] += weight;
            }
        }
        let mut groups = IndexMap::<_, Vec<usize>>::new();
        for i in order {
            let hit = &self.chunks[i];
            if (hit.kind == "dictation" && !visibility.dictations)
                || hit
                    .object_type
                    .as_deref()
                    .is_some_and(|t| !visibility.topic(t))
            {
                continue;
            }
            let group = groups
                .entry((&hit.id, hit.object_id.as_deref().filter(|s| !s.is_empty())))
                .or_default();
            if group.iter().any(|&j| {
                let other = &self.chunks[j];
                hit.field == other.field
                    && hit.at == other.at
                    && hit.snippet == other.snippet
                    && hit.snippet_cut == other.snippet_cut
            }) {
                continue;
            }
            if hit.snippet == hit.title
                && hit.snippet_cut == hit.title_cut
                && group.first().is_some_and(|&j| scores[i] <= scores[j])
            {
                continue;
            }
            if group.len() >= per_entry && group.last().is_some_and(|&j| scores[j] >= scores[i]) {
                continue;
            }
            group.push(i);
            group.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
            group.truncate(per_entry);
        }
        let mut result = groups.into_values().flatten().collect::<Vec<_>>();
        result.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        result.truncate(limit);
        result.into_iter().map(|i| self.chunks[i].clone()).collect()
    }
}
