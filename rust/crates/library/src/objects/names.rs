use super::{extra, list, normalized, string, topic_key, topic_type_key};
use crate::{Entry, Segment};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]{3,}").unwrap());

/// Build once per analysis and score each chunk against distinct tokens.
/// Aliases are strictly local. Only the canonical title and type enter a prompt.
#[derive(Default)]
pub struct NameIndex {
    tokens: HashMap<String, Vec<usize>>,
    topics: Vec<Name>,
}

struct Name {
    key: String,
    type_key: String,
    kind: String,
    title: String,
}

impl NameIndex {
    pub fn new(all: &[&Entry]) -> Self {
        let mut tokens = HashMap::<String, Vec<usize>>::new();
        let mut topics = vec![];
        for entry in all {
            if entry.kind == "dictation" || extra(entry, "deleted") == true {
                continue;
            }
            for topic in &entry.objects {
                if matches!(string(&topic["type"]), "file" | "link") {
                    continue;
                }
                let id = topics.len();
                topics.push(Name {
                    key: topic_key(topic),
                    type_key: topic_type_key(topic),
                    kind: string(topic.get("customType").unwrap_or(&topic["type"])).to_owned(),
                    title: string(&topic["title"]).to_owned(),
                });
                for name in std::iter::once(string(&topic["title"]))
                    .chain(list(&topic["aliases"]).iter().map(string))
                {
                    for word in WORDS.find_iter(&normalized(name)) {
                        let group = tokens.entry(word.as_str().to_owned()).or_default();
                        if group.last() != Some(&id) {
                            group.push(id)
                        }
                    }
                }
            }
        }
        Self { tokens, topics }
    }

    pub fn names(
        &self,
        segments: &[Segment],
        allowed: Option<&HashSet<String>>,
        notes: &str,
    ) -> Vec<Value> {
        let mut scores = IndexMap::<usize, usize>::new();
        let mut seen = HashSet::new();
        for text in std::iter::once(notes).chain(segments.iter().map(|s| s.text.as_str())) {
            for word in WORDS.find_iter(&normalized(text)) {
                let Some((token, ids)) = self.tokens.get_key_value(word.as_str()) else {
                    continue;
                };
                if !seen.insert(token) {
                    continue;
                }
                for &id in ids {
                    if allowed.is_none_or(|a| a.contains(&self.topics[id].type_key)) {
                        *scores.entry(id).or_default() += 1;
                    }
                }
            }
        }
        scores.sort_by(|_, a, _, b| b.cmp(a));
        let mut names = IndexMap::new();
        for (id, _) in scores {
            let topic = &self.topics[id];
            let title = &topic.title;
            let end = title
                .char_indices()
                .scan(0, |len, (i, c)| {
                    *len += c.len_utf16();
                    Some((i, *len))
                })
                .find(|(_, len)| *len > 240)
                .map_or(title.len(), |(i, _)| i);
            names.insert(&topic.key, json!({"type":topic.kind,"title":&title[..end]}));
            if names.len() == 60 {
                break;
            }
        }
        names.into_values().collect()
    }
}
