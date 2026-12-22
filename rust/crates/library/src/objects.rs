//! Native object catalog. The graph is derived from entry metadata at read
//! time. A referenced object has one owner even if mentioned in many entries.
use crate::{Entry, Error, Library, Result, normalize_topic_text as normalized, topic_valid};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
mod mentions;
mod relations;
pub use relations::{RelationEdit, UnlinkRelation};
mod names;
mod suggestions;
#[cfg(test)]
mod tests;
mod types;
pub use mentions::{object_mention_ids, unlink_object_mentions, valid_recording_mentions};
pub use names::NameIndex;
pub use suggestions::{
    apply_suggestions, merge_analyzed_objects, new_suggestions, pending_suggestions,
};
pub use types::{
    COLORS, CatalogType, TYPES, TypePlan, can_reclassify, default_icon, plan_type_change,
    type_catalog, type_label, valid_topic_styles,
};

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn extra<'a>(entry: &'a Entry, key: &str) -> &'a Value {
    entry.extra.get(key).unwrap_or(&Value::Null)
}
pub fn topic_type_key(topic: &Value) -> String {
    if topic["type"] == "custom" {
        format!("custom:{}", normalized(string(&topic["customType"])))
    } else {
        string(&topic["type"]).into()
    }
}
fn key_for(topic: &Value, title: &str) -> String {
    if topic["type"] == "file" && topic["file"].is_object() {
        return json!(["file", topic["file"]["id"]]).to_string();
    }
    if topic["type"] == "link"
        && let Ok(url) = url::Url::parse(string(&topic["url"]))
    {
        return json!(["link", url.as_str()]).to_string();
    }
    let title = normalized(title);
    if topic["type"] == "task"
        && topic["origin"] == "manual"
        && !string(&topic["id"]).is_empty()
        && matches!(title.as_str(), "новая задача" | "new task")
    {
        return json!(["task", "untitled", topic["id"]]).to_string();
    }
    json!([topic_type_key(topic), title]).to_string()
}
pub fn topic_key(topic: &Value) -> String {
    key_for(topic, string(&topic["title"]))
}
pub fn topic_enabled(settings: &Value, topic: &Value) -> bool {
    match string(&topic["type"]) {
        "file" | "link" => true,
        "task" => settings["showTasks"] != false,
        _ => settings["showObjects"] == true,
    }
}
pub fn aliases(values: impl IntoIterator<Item = impl AsRef<str>>, title: &str) -> Vec<String> {
    let mut keys = HashSet::from([normalized(title)]);
    values
        .into_iter()
        .map(|value| {
            value
                .as_ref()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty() && keys.insert(normalized(s)))
        .collect()
}
#[derive(Clone, Copy, Debug)]
pub struct Occurrence<'a> {
    pub topic: &'a Value,
    pub entry: &'a Entry,
    pub when: f64,
    pub reference: bool,
    pub link: Option<&'a Value>,
}
impl<'a> Occurrence<'a> {
    pub fn source(&self) -> &'a Value {
        self.link.unwrap_or(self.topic)
    }
    pub fn id(&self) -> &'a str {
        self.link
            .map(|o| string(&o["topicId"]))
            .unwrap_or_else(|| string(&self.topic["id"]))
    }
    pub fn to_topic(&self) -> Value {
        let Some(link) = self.link else {
            return self.topic.clone();
        };
        let mut topic = link.clone();
        let fields = topic.as_object_mut().unwrap();
        fields.remove("topicId");
        topic["id"] = link["topicId"].clone();
        for field in ["type", "customType", "title"] {
            if let Some(value) = self.topic.get(field) {
                topic[field] = value.clone()
            }
        }
        topic["origin"] =
            if link["channel"].is_string() || !string(&link["noteQuote"]).is_empty() {
                "analysis"
            } else {
                "manual"
            }
            .into();
        topic
    }
}
#[derive(Debug)]
pub struct Group<'a> {
    pub key: String,
    pub primary: Occurrence<'a>,
    pub occurrences: Vec<Occurrence<'a>>,
    pub links: Vec<String>,
}

pub fn groups(lib: &Library) -> Vec<Group<'_>> {
    object_index(&lib.entries(), Some(lib.settings()))
}

// Unlinking needs only ownership. Construct its ID lookup without computing
// the whole graph or parsing every Markdown description a second time.
struct Index<'a> {
    occurrences: Vec<(Occurrence<'a>, String)>,
    by_id: HashMap<&'a str, String>,
}

fn indexed<'a>(
    entries: &[&'a Entry],
    settings: Option<&Value>,
    draft: Option<(&str, &'a Value)>,
) -> Index<'a> {
    let mut occurrences = vec![];
    for &entry in entries {
        if extra(entry, "deleted") == true {
            continue;
        }
        for topic in &entry.objects {
            let topic = match draft {
                Some((source, value)) if entry.id == source && topic["id"] == value["id"] => value,
                _ => topic,
            };
            if settings.is_some_and(|p| !topic_enabled(p, topic)) {
                continue;
            }
            occurrences.push((
                Occurrence {
                    topic,
                    entry,
                    when: entry.created_at as f64 + topic["at"].as_f64().unwrap_or(0.),
                    reference: false,
                    link: None,
                },
                topic_key(topic),
            ));
        }
    }
    occurrences.sort_by(|(a, _), (b, _)| b.when.total_cmp(&a.when));
    let mut by_id = HashMap::new();
    for (item, key) in &occurrences {
        let id = item.id();
        if !by_id.contains_key(id) || extra(item.entry, "syncConflictOf").is_null() {
            by_id.insert(id, key.clone());
        }
    }
    Index { occurrences, by_id }
}

pub fn object_index<'a>(entries: &[&'a Entry], settings: Option<&Value>) -> Vec<Group<'a>> {
    graph(entries, settings, None).groups
}

pub struct DraftIndex<'a> {
    pub groups: Vec<Group<'a>>,
    pub by_id: HashMap<&'a str, String>,
}

/// Substitute an unsaved description and outgoing links without copying
/// the source's transcript or mutating the library.
pub fn draft_index<'a>(lib: &'a Library, draft: Option<(&str, &'a Value)>) -> DraftIndex<'a> {
    graph(&lib.entries(), Some(lib.settings()), draft)
}

fn graph<'a>(
    entries: &[&'a Entry],
    settings: Option<&Value>,
    draft: Option<(&str, &'a Value)>,
) -> DraftIndex<'a> {
    let Index { occurrences, by_id } = indexed(entries, settings, draft);
    let mut groups = IndexMap::<String, Group>::new();
    for (item, key) in &occurrences {
        let group = groups.entry(key.clone()).or_insert_with(|| Group {
            key: key.clone(),
            primary: *item,
            occurrences: vec![],
            links: vec![],
        });
        if extra(item.entry, "objectRecord") == true
            && extra(group.primary.entry, "objectRecord") != true
        {
            group.primary = *item
        }
        group.occurrences.push(*item);
    }
    let connect = |groups: &mut IndexMap<String, Group<'a>>, source: &str, id: &str| {
        let Some(target) = by_id.get(id).filter(|target| *target != source) else {
            return;
        };
        for (key, other) in [(source, target.as_str()), (target.as_str(), source)] {
            let links = &mut groups.get_mut(key).unwrap().links;
            if !links.iter().any(|link| link == other) {
                links.push(other.to_owned())
            }
        }
    };
    for (item, key) in occurrences {
        for id in list(&item.topic["related"]) {
            connect(&mut groups, &key, string(id));
        }
        for id in object_mention_ids(string(&item.topic["description"])) {
            connect(&mut groups, &key, &id);
        }
    }
    for &entry in entries {
        if entry.kind == "dictation"
            || extra(entry, "objectRecord") == true
            || extra(entry, "deleted") == true
        {
            continue;
        }
        let links = list(extra(entry, "objectLinks"));
        if links.is_empty() {
            continue;
        }
        let mut seen: HashSet<_> = entry.objects.iter().map(topic_key).collect();
        for link in links {
            let Some(key) = by_id.get(string(&link["topicId"])) else {
                continue;
            };
            if !seen.insert(key.clone()) {
                continue;
            }
            let group = groups.get_mut(key).unwrap();
            group.occurrences.push(Occurrence {
                topic: group.primary.topic,
                entry,
                reference: true,
                link: Some(link),
                when: entry.created_at as f64 + link["at"].as_f64().unwrap_or(0.),
            });
            for id in list(&link["related"]) {
                connect(&mut groups, key, string(id));
            }
        }
    }
    DraftIndex {
        groups: groups.into_values().collect(),
        by_id,
    }
}

fn editable<'a>(lib: &'a Library, entry_id: &str, revision: i64) -> Result<&'a Entry> {
    let entry = lib.get(entry_id).ok_or(Error::NotFound)?;
    if entry.updated_at != revision
        || matches!(
            entry.status.as_str(),
            "recording" | "processing" | "importing"
        )
    {
        return Err(Error::Changed);
    }
    Ok(entry)
}
impl Library {
    /// Append to the selected recording without replacing its other objects,
    /// source files, suggestions or links. A stale segment index is rejected.
    pub fn add_recording_object(
        &mut self,
        entry_id: &str,
        revision: i64,
        segment: Option<usize>,
        topic: Value,
    ) -> Result<()> {
        self.add_recording_object_with_related(entry_id, revision, segment, topic, &[])
    }

    pub fn add_recording_object_with_related(
        &mut self,
        entry_id: &str,
        revision: i64,
        segment: Option<usize>,
        mut topic: Value,
        drafts: &[Value],
    ) -> Result<()> {
        let e = editable(self, entry_id, revision)?;
        if e.kind == "dictation"
            || extra(e, "objectRecord") == true
            || !topic.is_object()
            || !topic_enabled(self.settings(), &topic)
            || e.objects.iter().any(|o| o["id"] == topic["id"])
        {
            return Err(Error::InvalidEntry);
        }
        if let Some(index) = segment {
            let source = e.segments.get(index).ok_or(Error::Changed)?;
            topic["at"] = source.start.into();
            topic["channel"] = source.channel.as_str().into();
        }
        if !topic_valid(&topic) || string(&topic["title"]).trim().is_empty() {
            return Err(Error::InvalidEntry);
        }
        let related = self.related_object_entries(&topic, drafts)?;
        let mut objects = e.objects.clone();
        objects.push(topic);
        self.update_with_related(entry_id, json!({"objects":objects}), related)
    }

    fn object_entry(&self, topic: Value) -> Result<Entry> {
        if !topic_valid(&topic)
            || !topic_enabled(self.settings(), &topic)
            || string(&topic["title"]).trim().is_empty()
        {
            return Err(Error::InvalidEntry);
        }
        let mut entry = Entry::new("note", string(&topic["title"]));
        entry.status = "ready".into();
        entry.extra.insert("objectRecord".into(), true.into());
        entry.extra.insert("source".into(), "".into());
        entry.objects.push(topic);
        Ok(entry)
    }

    pub fn create_object(&mut self, topic: Value) -> Result<String> {
        self.create_object_with_related(topic, &[])
    }

    /// Validate the complete selection before storing any inline drafts.
    /// Publishing the new entries together also avoids rewriting the full
    /// Markdown object mirror after every relation added in one dialog.
    pub fn create_object_with_related(&mut self, topic: Value, drafts: &[Value]) -> Result<String> {
        self.storage.assert_writable()?;
        let parent = self.object_entry(topic)?;
        let id = parent.id.clone();
        if drafts.is_empty() {
            self.put(parent)?;
            return Ok(id);
        }
        let mut entries = self.related_object_entries(&parent.objects[0], drafts)?;
        entries.push(parent);
        self.write_new_entries(entries)?;
        Ok(id)
    }

    fn related_object_entries(&self, topic: &Value, drafts: &[Value]) -> Result<Vec<Entry>> {
        if drafts.is_empty() {
            return Ok(Vec::new());
        }
        let selected = list(&topic["related"]);
        let mut existing = self
            .entries
            .values()
            .flat_map(|e| &e.objects)
            .filter_map(|o| o["id"].as_str())
            .collect::<HashSet<_>>();
        let mut entries = Vec::new();
        for item in drafts {
            if selected.contains(&item["id"]) && existing.insert(string(&item["id"])) {
                entries.push(self.object_entry(item.clone())?);
            }
        }
        Ok(entries)
    }

    // Called at the end of the existing-entry batch. If a new entry fails,
    // its batch removes earlier new files and the outer batch restores edits.
    fn write_related_entries(&mut self, related: Vec<Entry>) -> Result<()> {
        let count = related.len();
        self.write_new_entries(related)?;
        // Existing edit flows counted each newly created object separately.
        self.revision += count.saturating_sub(1) as u64;
        Ok(())
    }

    fn update_with_related(&mut self, id: &str, patch: Value, related: Vec<Entry>) -> Result<()> {
        if related.is_empty() {
            return self.update(id, patch);
        }
        self.storage.assert_writable()?;
        let old = self.entries.get(id).ok_or(Error::NotFound)?.clone();
        let next = Self::edited_entry(&old, patch)?;
        next.validate()?;
        self.write_entry_batch(std::slice::from_ref(&next), |lib| {
            lib.write_related_entries(related)
        })?;
        self.entries.insert(id.into(), next.into());
        self.revision += 1;
        self.remove_unused_attachments(&old, &self.entries[id])?;
        if self.settings["markdownObjects"] == true {
            self.refresh_markdown();
        }
        self.refresh_transcript(id);
        Ok(())
    }

    pub fn save_object(&mut self, entry_id: &str, revision: i64, topic: Value) -> Result<()> {
        self.save_object_with_related(entry_id, revision, topic, &[], &HashSet::new(), &[])
    }

    pub fn save_object_with_related(
        &mut self,
        entry_id: &str,
        revision: i64,
        topic: Value,
        pairs: &[UnlinkRelation],
        analyzing: &HashSet<String>,
        drafts: &[Value],
    ) -> Result<()> {
        if analyzing.contains(entry_id) {
            return Err(Error::Changed);
        }
        if !topic_valid(&topic) || string(&topic["title"]).trim().is_empty() {
            return Err(Error::InvalidEntry);
        }
        let e = editable(self, entry_id, revision)?;
        let mut objects = e.objects.clone();
        let index = objects
            .iter()
            .position(|o| o["id"] == topic["id"])
            .ok_or(Error::NotFound)?;
        let related = self.related_object_entries(&topic, drafts)?;
        let mut patch = json!({});
        if extra(e, "objectRecord") == true {
            patch["title"] = topic["title"].clone()
        }
        objects[index] = topic;
        patch["objects"] = objects.into();
        if pairs.is_empty() {
            return self.update_with_related(entry_id, patch, related);
        }
        self.unlink_relations_with_related(
            pairs,
            analyzing,
            Some(RelationEdit::Update {
                id: entry_id,
                revision,
                patch,
                new_types: &[],
            }),
            related,
        )
    }
    pub fn remove_object(&mut self, entry_id: &str, revision: i64, id: &str) -> Result<()> {
        self.remove_object_checked(entry_id, revision, id, &HashSet::new())
    }
    pub fn connect_objects(&mut self, source: &str, target: &str) -> Result<()> {
        self.connect_objects_checked(source, target, &HashSet::new())
    }

    pub fn connect_objects_checked(
        &mut self,
        source: &str,
        target: &str,
        analyzing: &HashSet<String>,
    ) -> Result<()> {
        let all = groups(self);
        let source = all
            .iter()
            .find(|g| g.key == source)
            .ok_or(Error::NotFound)?;
        let target = all
            .iter()
            .find(|g| g.key == target)
            .ok_or(Error::NotFound)?;
        if analyzing.contains(&source.primary.entry.id) {
            return Err(Error::Changed);
        }
        let mut topic = source.primary.topic.clone();
        let mut related = list(&topic["related"]).to_vec();
        if source.key == target.key || source.links.contains(&target.key) || related.len() >= 64 {
            return Err(Error::InvalidEntry);
        }
        related.push(target.primary.id().into());
        topic["related"] = related.into();
        topic["origin"] = "manual".into();
        let e = source.primary.entry;
        let id = e.id.clone();
        self.save_object(&id, e.updated_at, topic)
    }
}
