use super::{editable, extra, key_for, list, string, topic_enabled, topic_key, topic_type_key};
use crate::{Entry, Error, Library, Result, entry::now};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// A title wins over an alias. An ambiguous alias or stale existingId is
/// neither a match nor an invitation to manufacture a duplicate.
struct Catalog<'a> {
    titles: HashMap<String, &'a Value>,
    aliases: HashMap<String, Option<String>>,
    by_id: HashMap<&'a str, &'a Value>,
}
enum Match<'a> {
    Known(&'a Value),
    Unresolved,
    New,
}
impl<'a> Catalog<'a> {
    fn new(all: &[&'a Entry]) -> Self {
        let mut result = Self {
            titles: HashMap::new(),
            aliases: HashMap::new(),
            by_id: HashMap::new(),
        };
        let mut records = HashSet::new();
        for &e in all
            .iter()
            .filter(|e| e.kind != "dictation" && extra(e, "deleted") != true)
        {
            for topic in &e.objects {
                if matches!(string(&topic["type"]), "file" | "link") {
                    continue;
                }
                let id = string(&topic["id"]);
                if extra(e, "syncConflictOf").is_null() || !result.by_id.contains_key(id) {
                    result.by_id.insert(id, topic);
                }
                let key = topic_key(topic);
                if (extra(e, "objectRecord") == true && records.insert(key.clone()))
                    || !result.titles.contains_key(&key)
                {
                    result.titles.insert(key.clone(), topic);
                }
                for alias in list(&topic["aliases"]) {
                    result
                        .aliases
                        .entry(key_for(topic, string(alias)))
                        .and_modify(|v| {
                            if v.as_ref() != Some(&key) {
                                *v = None
                            }
                        })
                        .or_insert_with(|| Some(key.clone()));
                }
            }
        }
        result
    }
    fn lookup(&self, topic: &Value) -> Match<'a> {
        if let Some(id) = topic["existingId"].as_str() {
            return self
                .by_id
                .get(id)
                .map_or(Match::Unresolved, |&v| Match::Known(v));
        }
        let key = topic_key(topic);
        if let Some(&v) = self.titles.get(&key) {
            return Match::Known(v);
        }
        match self.aliases.get(&key) {
            None => Match::New,
            Some(None) => Match::Unresolved,
            Some(Some(key)) => Match::Known(self.titles[key]),
        }
    }
}

fn copy_fields(dest: &mut Value, source: &Value, keys: &[&str]) {
    for &key in keys {
        if let Some(value) = source.get(key) {
            dest[key] = value.clone()
        }
    }
}

pub fn merge_analyzed_objects(current: &[Value], incoming: &[Value]) -> Vec<Value> {
    let mut result = current.to_vec();
    let mut indexes = HashMap::new();
    let mut ids = HashMap::new();
    for (i, o) in current.iter().enumerate() {
        indexes.entry(topic_key(o)).or_insert(i);
    }
    for topic in incoming {
        let key = topic_key(topic);
        if let Some(&i) = indexes.get(&key) {
            let existing = &mut result[i];
            ids.insert(string(&topic["id"]), string(&existing["id"]).to_owned());
            if existing["origin"] != "manual" {
                for field in ["description", "assignee"] {
                    if existing[field].is_null() {
                        copy_fields(existing, topic, &[field]);
                    }
                }
            }
            if existing["origin"] == "analysis" && existing["priority"].is_null() {
                copy_fields(existing, topic, &["priority"])
            }
            if string(&existing["noteQuote"]).is_empty() {
                copy_fields(existing, topic, &["noteQuote"])
            }
            if !list(&topic["evidence"]).is_empty() {
                let mut unique = HashSet::new();
                existing["evidence"] = list(&existing["evidence"])
                    .iter()
                    .chain(list(&topic["evidence"]))
                    .filter(|item| unique.insert((item["channel"].clone(), item["at"].clone())))
                    .take(8)
                    .cloned()
                    .collect();
            }
        } else {
            indexes.insert(key, result.len());
            let mut item = topic.clone();
            if let Some(fields) = item.as_object_mut() {
                fields.remove("related");
            }
            ids.insert(string(&topic["id"]), string(&item["id"]).to_owned());
            result.push(item);
        }
    }
    for topic in incoming {
        if !topic["related"].is_array() {
            continue;
        }
        let target = &mut result[indexes[&topic_key(topic)]];
        let mut links = list(&target["related"]).to_vec();
        for id in list(&topic["related"])
            .iter()
            .filter_map(|v| ids.get(string(v)))
        {
            if *id != target["id"] && !links.iter().any(|v| v == id) {
                links.push(id.as_str().into())
            }
        }
        links.truncate(64);
        target["related"] = links.into();
    }
    result
}

fn link_suggestion(item: &Value, target: &Value) -> Option<Value> {
    if target["type"] == "task"
        || (list(&item["evidence"]).is_empty() && string(&item["noteQuote"]).is_empty())
    {
        return None;
    }
    let mut link = json!({"existingId":target["id"]});
    copy_fields(
        &mut link,
        item,
        &[
            "id",
            "at",
            "channel",
            "noteQuote",
            "evidence",
            "related",
            "origin",
        ],
    );
    copy_fields(&mut link, target, &["type", "customType", "title"]);
    Some(link)
}

/// Re-check names against the current catalog for the review panel.
/// A separate recording can introduce a match after analysis finished.
pub fn pending_suggestions(lib: &Library, record: &Entry) -> Vec<Value> {
    let prefs = lib.settings();
    let pending = list(extra(record, "suggestions"));
    if record.kind == "dictation" || prefs["objectMode"] == "off" || pending.is_empty() {
        return Vec::new();
    }
    let catalog = Catalog::new(&lib.entries());
    pending
        .iter()
        .filter(|item| topic_enabled(prefs, item))
        .map(|item| {
            if let Match::Known(target) = catalog.lookup(item)
                && let Some(link) = link_suggestion(item, target)
            {
                return link;
            }
            item.clone()
        })
        .collect()
}

fn resolve_matches(
    incoming: &[Value],
    all: &[&Entry],
    p: &Value,
    record: Option<&Entry>,
) -> Vec<Value> {
    if p["objectMode"] == "off" || incoming.is_empty() {
        return vec![];
    }
    let catalog = Catalog::new(all);
    let mut attached = HashSet::new();
    if let Some(e) = record {
        attached.extend(e.objects.iter().map(topic_key));
        attached.extend(
            list(extra(e, "objectLinks"))
                .iter()
                .filter_map(|link| catalog.by_id.get(string(&link["topicId"])))
                .map(|o| topic_key(o)),
        );
    }
    let mut matches = vec![];
    for item in incoming.iter().filter(|o| topic_enabled(p, o)) {
        match catalog.lookup(item) {
            Match::New if !attached.contains(&topic_key(item)) => matches.push(item.clone()),
            Match::Known(target)
                if record.is_some()
                    && topic_enabled(p, target)
                    && !attached.contains(&topic_key(target)) =>
            {
                if let Some(link) = link_suggestion(item, target) {
                    matches.push(link);
                }
            }
            _ => {}
        }
    }
    merge_analyzed_objects(&[], &matches)
}

pub fn new_suggestions(
    incoming: &[Value],
    all: &[&Entry],
    settings: &Value,
    record: Option<&Entry>,
) -> Vec<Value> {
    let excluded = list(&settings["excludedAnalysisTypes"]);
    let selected = incoming
        .iter()
        .filter(|o| !excluded.iter().any(|key| key == &topic_type_key(o)))
        .cloned()
        .collect::<Vec<_>>();
    resolve_matches(&selected, all, settings, record)
}
fn save_list(e: &mut Entry, key: &str, items: Vec<Value>) {
    if items.is_empty() {
        e.extra.remove(key);
    } else {
        e.extra.insert(key.into(), items.into());
    }
}
fn original_id(o: &Value) -> &str {
    string(&o["id"])
}
fn target_id(o: &Value) -> &str {
    o["existingId"].as_str().unwrap_or_else(|| original_id(o))
}

pub fn apply_suggestions(entry: &Entry, incoming: &[Value], remaining: &[Value]) -> Entry {
    let mut result = entry.clone();
    let mut links = list(extra(entry, "objectLinks")).to_vec();
    let mut ids = entry
        .objects
        .iter()
        .map(original_id)
        .chain(links.iter().map(|l| string(&l["topicId"])))
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let remap = incoming
        .iter()
        .map(|o| (original_id(o), target_id(o)))
        .collect::<HashMap<_, _>>();
    ids.extend(remap.values().map(|s| s.to_string()));
    let mut edges = list(extra(entry, "suggestions"))
        .iter()
        .map(|o| (original_id(o).to_owned(), list(&o["related"]).to_vec()))
        .collect::<HashMap<_, _>>();
    let pending = remaining.iter().map(original_id).collect::<HashSet<_>>();
    let mut resolve = |o: &Value, unpublished: bool| {
        let mut related = vec![];
        let source = edges
            .get(original_id(o))
            .cloned()
            .unwrap_or_else(|| list(&o["related"]).to_vec());
        for other in source.iter().map(string) {
            let id = remap.get(other).copied().unwrap_or(other);
            if id == target_id(o) {
                continue;
            }
            if ids.contains(id) || (unpublished && pending.contains(id)) {
                if !related.iter().any(|item: &Value| item == id) {
                    related.push(Value::from(id))
                }
            } else if !unpublished
                && pending.contains(id)
                && let Some(back) = edges.get_mut(id)
            {
                back.push(o["id"].clone());
            }
        }
        related.truncate(64);
        let mut topic = o.clone();
        topic["related"] = related.into();
        topic
    };
    for topic in incoming {
        let value = resolve(topic, false);
        if let Some(id) = value["existingId"].as_str() {
            let mut link = json!({"topicId":id});
            copy_fields(
                &mut link,
                &value,
                &["at", "channel", "evidence", "noteQuote", "related"],
            );
            links.push(link)
        } else {
            result.objects.push(value)
        }
    }
    let suggestions = remaining.iter().map(|o| resolve(o, true)).collect();
    save_list(&mut result, "objectLinks", links);
    save_list(&mut result, "suggestions", suggestions);
    result
}

impl Library {
    pub fn review_objects(
        &mut self,
        entry_id: &str,
        revision: i64,
        accepted: &[&str],
        rejected: &[&str],
    ) -> Result<()> {
        let e = editable(self, entry_id, revision)?;
        let p = self.settings();
        if e.kind == "dictation" || p["objectMode"] == "off" || !extra(e, "suggestions").is_array()
        {
            return Err(Error::Changed);
        }
        let items = list(extra(e, "suggestions"));
        let selected = items
            .iter()
            .filter(|o| accepted.contains(&original_id(o)) && !rejected.contains(&original_id(o)))
            .cloned()
            .collect::<Vec<_>>();
        let remaining = items
            .iter()
            .filter(|o| {
                !topic_enabled(p, o)
                    || (!accepted.contains(&original_id(o)) && !rejected.contains(&original_id(o)))
            })
            .cloned()
            .collect::<Vec<_>>();
        let incoming = resolve_matches(&selected, &self.entries(), p, Some(e));
        let mut next = apply_suggestions(e, &incoming, &remaining);
        next.updated_at = now().max(revision + 1);
        self.put(next)
    }

    pub fn link_object(
        &mut self,
        entry_id: &str,
        revision: i64,
        topic_id: &str,
        linked: bool,
    ) -> Result<()> {
        let e = editable(self, entry_id, revision)?;
        if e.kind == "dictation" || extra(e, "objectRecord") == true {
            return Err(Error::InvalidEntry);
        }
        let catalog = Catalog::new(&self.entries());
        let target = catalog.by_id.get(topic_id).ok_or(Error::NotFound)?;
        if !topic_enabled(self.settings(), target) {
            return Err(Error::InvalidEntry);
        }
        let mut links = list(extra(e, "objectLinks")).to_vec();
        let mut next = e.clone();
        if !linked {
            links.retain(|v| v["topicId"] != topic_id);
            save_list(&mut next, "objectLinks", links);
        } else {
            let key = topic_key(target);
            if e.objects.iter().any(|o| topic_key(o) == key)
                || links.iter().any(|l| {
                    catalog
                        .by_id
                        .get(string(&l["topicId"]))
                        .is_some_and(|o| topic_key(o) == key)
                })
            {
                return Err(Error::InvalidEntry);
            }
            let suggestions = list(extra(e, "suggestions"));
            if let Some(found) = suggestions
                .iter()
                .find(|o| matches!(catalog.lookup(o),Match::Known(v) if v["id"]==topic_id))
            {
                let mut item = found.clone();
                item["existingId"] = topic_id.into();
                let remaining = suggestions
                    .iter()
                    .filter(|o| o["id"] != found["id"])
                    .cloned()
                    .collect::<Vec<_>>();
                next = apply_suggestions(e, &[item], &remaining);
            } else {
                links.push(json!({"topicId":topic_id,"at":0}));
                save_list(&mut next, "objectLinks", links);
            }
        }
        next.updated_at = now().max(revision + 1);
        self.put(next)
    }
}
