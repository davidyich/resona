use crate::{
    LibraryIndex, SearchHit,
    search::{Cut, Visibility},
};
use resona_library::Library;
use serde_json::{Value, json};
use std::collections::HashMap;

const REFUSED: &str = "{\"error\":\"Request refused or item unavailable\"}\n";
const PAGE: usize = 4000;
const MAX_OFFSET: u64 = 9_007_199_254_740_991;

pub(crate) fn enabled(lib: &Library) -> bool {
    lib.is_writable()
        && ["cliEnabled", "onboarded", "modelsReviewed"]
            .iter()
            .all(|&k| lib.settings()[k] == true)
}

pub(crate) struct Snapshot {
    visibility: Visibility,
    records: HashMap<String, Record>,
    index: LibraryIndex,
}

struct Record {
    title: String,
    kind: String,
    created_at: i64,
    text: String,
}

impl Snapshot {
    pub fn from_library(lib: &Library) -> Self {
        let visibility = Visibility::from_library(lib);
        let mut result = Self {
            visibility,
            index: LibraryIndex::default(),
            records: HashMap::new(),
        };
        result.refresh(lib);
        result
    }

    pub fn refresh(&mut self, lib: &Library) {
        let visibility = Visibility::from_library(lib);
        if !self.index.update(lib) && self.visibility == visibility {
            return;
        }
        self.visibility = visibility;
        self.records.clear();
        for e in lib.entries() {
            if e.kind == "dictation" && !visibility.dictations {
                continue;
            }
            let objects = e
                .objects
                .iter()
                .filter(|o| visibility.topic(o["type"].as_str().unwrap_or_default()))
                .map(|o| {
                    [&o["title"], &o["description"]]
                        .into_iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" — ")
                })
                .collect::<Vec<_>>();
            if e.extra.get("objectRecord").is_some_and(|v| v == true) && objects.is_empty() {
                continue;
            }
            let text = std::iter::once(e.notes.as_str())
                .chain(objects.iter().map(String::as_str))
                .chain(e.segments.iter().map(|s| s.text.as_str()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            self.records.insert(
                e.id.clone(),
                Record {
                    title: e.title.clone(),
                    kind: e.kind.clone(),
                    created_at: e.created_at,
                    text,
                },
            );
        }
    }

    pub fn respond(&self, input: &str, token: &str) -> String {
        self.query(input, token).unwrap_or_else(|| REFUSED.into())
    }

    fn query(&self, input: &str, token: &str) -> Option<String> {
        let request: Value = serde_json::from_str(input).ok()?;
        if request["auth"] != token {
            return None;
        }
        let value = request["value"].as_str()?;
        if value.encode_utf16().count() > 2000 {
            return None;
        }
        match request["op"].as_str()? {
            "search" => {
                let limit = optional_number(request.get("limit"), 5.)?;
                let hits =
                    self.index
                        .query(self.visibility, value, limit.clamp(0., 12.) as usize, 1);
                let mut out = String::from("{\"hits\":[");
                for (i, hit) in hits.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_hit(&mut out, hit)?;
                }
                out.push_str("]}\n");
                Some(out)
            }
            "get" => {
                let offset = optional_number(request.get("offset"), 0.)?;
                if !(0.0..=MAX_OFFSET as f64).contains(&offset) {
                    return None;
                }
                let offset = offset as usize;
                let entry = self.records.get(value)?;
                let mut units = entry.text.encode_utf16().skip(offset);
                let text = units.by_ref().take(PAGE).collect::<Vec<_>>();
                let next = if units.next().is_some() {
                    json!(offset + PAGE)
                } else {
                    Value::Null
                };
                Some(format!(
                    "{{\"id\":{},\"title\":{},\"kind\":{},\"createdAt\":{},\"text\":{},\"next\":{}}}\n",
                    json!(value),
                    json!(entry.title),
                    json!(entry.kind),
                    entry.created_at,
                    js_slice(&text),
                    next
                ))
            }
            _ => None,
        }
    }
}

// Keep SearchHit's serialization order and optional fields. Only JS number
// formatting and UTF-16 boundaries need special handling on the wire.
fn write_hit(out: &mut String, hit: &SearchHit) -> Option<()> {
    if hit.title_cut == Cut::default() && hit.snippet_cut == Cut::default() && hit.at.is_none() {
        out.push_str(&serde_json::to_string(hit).ok()?);
        return Some(());
    }
    let fields = serde_json::to_value(hit).ok()?;
    out.push('{');
    for (i, (key, value)) in fields.as_object()?.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(key);
        out.push_str("\":");
        let cut = match key.as_str() {
            "title" => hit.title_cut,
            "snippet" => hit.snippet_cut,
            _ => Cut::default(),
        };
        if cut == Cut::default() {
            out.push_str(&resona_library::sync::canonical(value));
        } else {
            let mut units: Vec<_> = value.as_str()?.encode_utf16().collect();
            if cut.first != 0 {
                *units.first_mut()? = cut.first;
            }
            if cut.last != 0 {
                *units.last_mut()? = cut.last;
            }
            out.push_str(&js_slice(&units));
        }
    }
    out.push('}');
    Some(())
}

fn optional_number(value: Option<&Value>, default: f64) -> Option<f64> {
    let Some(value) = value else {
        return Some(default);
    };
    value.as_f64().filter(|n| n.is_finite() && n.fract() == 0.)
}

// JavaScript slices UTF-16 code units, even if a page boundary splits a pair.
// JSON.stringify escapes the two lone surrogates. Replacing them with U+FFFD
// would silently corrupt the text when the consumer joins both pages.
fn js_slice(units: &[u16]) -> String {
    let first = units.first().filter(|c| (0xdc00..=0xdfff).contains(*c));
    let last = units.last().filter(|c| (0xd800..=0xdbff).contains(*c));
    let start = usize::from(first.is_some());
    let end = units.len() - usize::from(last.is_some());
    let mut result = serde_json::to_string(&String::from_utf16_lossy(&units[start..end])).unwrap();
    if let Some(low) = first {
        result.insert_str(1, &format!("\\u{low:04x}"))
    }
    if let Some(high) = last {
        result.insert_str(result.len() - 1, &format!("\\u{high:04x}"))
    }
    result
}
