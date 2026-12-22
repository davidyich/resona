use crate::{Reference, Source, len, list, mentions::eligible, string};
use resona_library::{Entry, normalize_topic_text};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};
use unicode_normalization::UnicodeNormalization;

const CATALOG_LIMIT: usize = 32;
const TAG_LIMIT: usize = 24;
const TAG_LENGTH: usize = 48;

fn key(tag: &str) -> String {
    normalize_topic_text(tag)
        .trim_start_matches(['#', ' '])
        .to_owned()
}

fn valid(tag: &str) -> bool {
    !tag.contains(',') && !tag.chars().any(char::is_control) && len(tag) <= TAG_LENGTH
}

fn stored(topic: &Value) -> impl Iterator<Item = &str> {
    list(&topic["tags"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|tag| valid(tag) && !key(tag).is_empty())
        .take(TAG_LIMIT)
}

pub(crate) fn validated_space(space: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    space
        .iter()
        .filter(|name| valid(name) && !key(name).is_empty() && seen.insert(key(name)))
        .take(TAG_LIMIT)
        .cloned()
        .collect()
}

pub(crate) fn space_tasks<'a>(
    entries: &'a [&'a Entry],
    space: &[String],
) -> impl Iterator<Item = Reference> + 'a {
    let active: HashSet<_> = space.iter().map(|name| key(name)).collect();
    entries
        .iter()
        .copied()
        .filter(|entry| eligible(entry))
        .flat_map(|entry| entry.objects.iter().map(move |topic| (entry, topic)))
        .filter(move |(_, topic)| {
            topic["type"] == "task" && stored(topic).any(|tag| active.contains(&key(tag)))
        })
        .map(|(entry, topic)| Reference::object(&entry.id, string(&topic["id"])))
}

fn mentions(question: &str, tag: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    question.match_indices(tag).any(|(start, _)| {
        !question[..start].chars().next_back().is_some_and(word)
            && !question[start + tag.len()..]
                .chars()
                .next()
                .is_some_and(word)
    })
}

#[derive(Default)]
pub(crate) struct TaskTags {
    pub active: Option<String>,
    // Kept in prompt order. Names preserve the spelling used by the task filter.
    pub names: Vec<String>,
}

impl TaskTags {
    pub fn collect(
        entries: &[&Entry],
        sources: &[Source],
        question: &str,
        active: Option<&str>,
    ) -> Self {
        let active = active.filter(|tag| valid(tag) && !key(tag).is_empty());
        let active_key = active.map(key);
        let question = normalize_topic_text(question);
        let source_tasks: HashSet<_> = sources
            .iter()
            .filter(|source| source.object_type.as_deref() == Some("task"))
            .filter_map(|source| Some((source.id.as_str(), source.object_id.as_deref()?)))
            .collect();
        let mut tags = HashMap::new();
        for entry in entries.iter().copied().filter(|entry| eligible(entry)) {
            for topic in entry.objects.iter().filter(|o| o["type"] == "task") {
                let in_context = source_tasks.contains(&(entry.id.as_str(), string(&topic["id"])));
                for tag in stored(topic) {
                    let (name, count, from_source) =
                        tags.entry(key(tag)).or_insert((tag, 0_usize, false));
                    if active == Some(tag)
                        || (active != Some(*name)
                            && ((in_context && !*from_source)
                                || (in_context == *from_source && tag < *name)))
                    {
                        *name = tag;
                    }
                    *count += 1;
                    *from_source |= in_context;
                }
            }
        }
        let active = active.map(|tag| {
            tags.get(&key(tag))
                .map_or(tag, |&(name, _, _)| name)
                .to_owned()
        });
        let mut ordered: Vec<_> = tags.into_iter().collect();
        ordered.sort_by_cached_key(|(key, (_, count, in_context))| {
            (
                Reverse(active_key.as_ref() == Some(key)),
                Reverse(mentions(&question, key)),
                Reverse(*in_context),
                Reverse(*count),
                key.clone(),
            )
        });
        let names = ordered
            .into_iter()
            .take(CATALOG_LIMIT)
            .map(|(_, (name, _, _))| name.to_owned())
            .collect();
        Self { active, names }
    }

    fn existing(&self, k: &str) -> Option<&String> {
        self.names.iter().find(|name| key(name) == k)
    }

    pub fn for_source<'a>(&'a self, topic: &'a Value) -> Vec<&'a str> {
        // The global catalogue is truncated, but individual visible sources
        // keep all their own valid tags, including uncommon ones.
        let mut seen = HashSet::new();
        stored(topic)
            .filter(|tag| seen.insert(key(tag)))
            .map(|tag| self.existing(&key(tag)).map_or(tag, String::as_str))
            .collect()
    }

    pub fn for_task(&self, item: &Value) -> Vec<String> {
        let mut seen = HashSet::new();
        let explicit = list(&item["tags"]);
        let mut tags: Vec<_> = explicit
            .iter()
            .filter_map(Value::as_str)
            .filter(|tag| !tag.contains(',') && !tag.chars().any(char::is_control))
            .filter_map(|tag| {
                let normalized = tag.nfkc().collect::<String>();
                let name = normalized
                    .trim_start_matches(['#', ' '])
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let k = key(&name);
                let name = self
                    .active
                    .iter()
                    .chain(&self.names)
                    .find(|tag| key(tag) == k)
                    .unwrap_or(&name);
                (!k.is_empty() && valid(name) && seen.insert(k)).then(|| name.to_owned())
            })
            .take(TAG_LIMIT)
            .collect();
        if !tags.is_empty() || item["tags"].as_array().is_some_and(Vec::is_empty) {
            return tags;
        }
        if let Some(active) = &self.active {
            seen.insert(key(active));
            tags.push(active.clone());
        }
        tags.extend(
            list(&item["suggestedTags"])
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|tag| {
                    let k = key(tag);
                    let name = self.existing(&k)?;
                    seen.insert(k).then(|| name.clone())
                })
                .take(TAG_LIMIT - tags.len()),
        );
        tags
    }
}
