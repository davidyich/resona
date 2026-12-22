//! B2 relations are undirected in the graph even when only one occurrence
//! stores a related ID or a Markdown mention.
use super::{
    editable, extra, indexed, list, mentions, normalized, plan_type_change, string,
    valid_topic_styles,
};
use crate::{Entry, Error, Library, Result, entry::now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkRelation {
    pub source_id: String,
    pub target_id: String,
}

pub enum RelationEdit<'a> {
    Update {
        id: &'a str,
        revision: i64,
        patch: Value,
        new_types: &'a [Value],
    },
    Remove {
        id: &'a str,
        revision: i64,
    },
}

struct Removal<'a> {
    deleted: HashSet<String>,
    groups: HashMap<&'a str, String>,
    pairs: HashMap<String, HashSet<String>>,
}

impl<'a> Removal<'a> {
    fn new(entries: &[&'a Entry], pairs: &[UnlinkRelation], mut deleted: HashSet<String>) -> Self {
        // A conflict copy may still own the same ID. A different ID in the
        // same group does not own links to a deleted occurrence.
        if !deleted.is_empty() {
            for entry in entries {
                for o in &entry.objects {
                    deleted.remove(string(&o["id"]));
                }
            }
        }
        let groups = if pairs.is_empty() {
            HashMap::new()
        } else {
            indexed(entries, None, None).by_id
        };
        let mut removed = HashMap::<String, HashSet<String>>::new();
        for pair in pairs {
            let (Some(a), Some(b)) = (
                groups.get(pair.source_id.as_str()),
                groups.get(pair.target_id.as_str()),
            ) else {
                continue;
            };
            if a != b {
                removed.entry(a.clone()).or_default().insert(b.clone());
                removed.entry(b.clone()).or_default().insert(a.clone());
            }
        }
        Self {
            groups,
            deleted,
            pairs: removed,
        }
    }

    fn strip(&self, item: &Value, id: &str) -> Option<Value> {
        let targets = self.groups.get(id).and_then(|group| self.pairs.get(group));
        if targets.is_none() && self.deleted.is_empty() {
            return None;
        }
        let removed = |other: &str| {
            self.deleted.contains(other)
                || targets.is_some_and(|targets| {
                    self.groups
                        .get(other)
                        .is_some_and(|key| targets.contains(key))
                })
        };
        let mut out = Cow::Borrowed(item);
        let related = list(&item["related"]);
        if related.iter().any(|id| removed(string(id))) {
            out.to_mut()["related"] = Value::Array(
                related
                    .iter()
                    .filter(|id| !removed(string(id)))
                    .cloned()
                    .collect(),
            );
        }
        if item["assigneeId"].as_str().is_some_and(removed)
            && let Some(fields) = out.to_mut().as_object_mut()
        {
            for field in [
                "assignee",
                "assigneeId",
                "assigneeAutoRelated",
                "assigneeFromMention",
            ] {
                fields.remove(field);
            }
        }
        if let Some(text) = item["description"].as_str()
            && let Some(plain) = mentions::unlink_where(text, removed)
        {
            out.to_mut()["description"] = plain.into();
        }
        match out {
            Cow::Owned(next) => Some(next),
            Cow::Borrowed(_) => None,
        }
    }

    fn apply(&self, entry: &'a Entry) -> Cow<'a, Entry> {
        let mut next = Cow::Borrowed(entry);
        if !self.deleted.is_empty() {
            if let Some(notes) =
                mentions::unlink_where(&entry.notes, |id| self.deleted.contains(id))
            {
                next.to_mut().notes = notes;
            }
            if let Some((notes, marks)) = mentions::detach_recording(entry, &self.deleted) {
                next.to_mut().recording_notes = Some(notes);
                next.to_mut()
                    .extra
                    .insert("recordingMentions".into(), marks);
            }
        }
        for (i, topic) in entry.objects.iter().enumerate() {
            if let Some(value) = self.strip(topic, string(&topic["id"])) {
                next.to_mut().objects[i] = value;
            }
        }
        for (i, link) in list(extra(entry, "objectLinks")).iter().enumerate().rev() {
            let id = string(&link["topicId"]);
            let delete = self.deleted.contains(id);
            let changed = (!delete).then(|| self.strip(link, id)).flatten();
            if delete || changed.is_some() {
                let links = next
                    .to_mut()
                    .extra
                    .get_mut("objectLinks")
                    .unwrap()
                    .as_array_mut()
                    .unwrap();
                if let Some(value) = changed {
                    links[i] = value;
                } else {
                    links.remove(i);
                }
            }
        }
        next
    }
}

/// Remove only occurrences of the selected custom type. Standalone objects
/// are records of their own, while meetings and notes keep all other data.
pub(super) fn plan_type_removal(
    lib: &Library,
    source: &str,
    changes: &mut Vec<Entry>,
    deletions: &mut Vec<(String, Value)>,
) -> Result<()> {
    let matches = |o: &Value| super::topic_type_key(o) == source;
    let entries = lib.entries();
    let mut deleted = HashSet::new();
    let mut proposed = Vec::new();
    for &entry in &entries {
        let mut objects = Vec::new();
        for object in &entry.objects {
            if matches(object) {
                deleted.insert(string(&object["id"]).to_owned());
            } else {
                objects.push(object);
            }
        }
        let suggestions = list(extra(entry, "suggestions"));
        if objects.len() == entry.objects.len() && !suggestions.iter().any(matches) {
            proposed.push(Cow::Borrowed(entry));
            continue;
        }
        editable(lib, &entry.id, entry.updated_at)?;
        if extra(entry, "objectRecord") == true && objects.is_empty() {
            deletions.push((entry.id.clone(), Library::deleted_entry(entry)?));
            continue;
        }
        let mut patch = json!({"objects":objects});
        if !suggestions.is_empty() {
            patch["suggestions"] = suggestions
                .iter()
                .filter(|o| !matches(o))
                .cloned()
                .collect();
        }
        proposed.push(Cow::Owned(Library::edited_entry(entry, patch)?));
    }
    let remaining = proposed.iter().map(|e| e.as_ref()).collect::<Vec<_>>();
    let removal = Removal::new(&remaining, &[], deleted);
    for candidate in &proposed {
        let mut next = removal.apply(candidate);
        if let Some(items) = extra(candidate, "suggestions").as_array() {
            for (i, item) in items.iter().enumerate() {
                if let Some(clean) = removal.strip(item, string(&item["id"])) {
                    next.to_mut().extra.get_mut("suggestions").unwrap()[i] = clean;
                }
            }
        }
        if matches!(candidate, Cow::Borrowed(_)) && matches!(next, Cow::Borrowed(_)) {
            continue;
        }
        let mut next = next.into_owned();
        let old = lib.get(&next.id).ok_or(Error::Changed)?;
        next.updated_at = now().max(old.updated_at + 1);
        next.validate()?;
        changes.push(next);
    }
    Ok(())
}

impl Library {
    fn new_relation_types(&self, entry: &Entry, new_types: &[Value]) -> Result<Option<Value>> {
        if new_types.is_empty() {
            return Ok(None);
        }
        let mut styles = list(&self.settings["topicStyles"]).to_vec();
        for item in new_types {
            let name = normalized(string(&item["name"]));
            if !entry
                .objects
                .iter()
                .any(|o| o["type"] == "custom" && normalized(string(&o["customType"])) == name)
            {
                return Err(Error::InvalidEntry);
            }
            let mut plan = plan_type_change(
                self,
                &json!({
                    "kind":"save","name":item["name"],"description":item["description"],
                    "icon":"Shapes","color":"accent"
                }),
            )?;
            styles.push(plan.styles.pop().ok_or(Error::InvalidEntry)?);
        }
        let styles = Value::Array(styles);
        if !valid_topic_styles(&styles) {
            return Err(Error::InvalidEntry);
        }
        Ok(Some(json!({"topicStyles":styles})))
    }

    /// Resolve group ownership against the proposed edit, validate every
    /// affected source, then commit the originating edit last. A failed
    /// metadata write cannot leave the other side of a relation detached.
    pub fn unlink_relations(
        &mut self,
        pairs: &[UnlinkRelation],
        analyzing: &HashSet<String>,
        edit: Option<RelationEdit<'_>>,
    ) -> Result<()> {
        self.unlink_relations_with_related(pairs, analyzing, edit, Vec::new())
    }

    pub(super) fn unlink_relations_with_related(
        &mut self,
        pairs: &[UnlinkRelation],
        analyzing: &HashSet<String>,
        edit: Option<RelationEdit<'_>>,
        mut related: Vec<Entry>,
    ) -> Result<()> {
        self.storage.assert_writable()?;
        if pairs.len() > 128 {
            return Err(Error::InvalidEntry);
        }
        let mut candidate = None;
        let mut tombstone = None;
        let mut settings = None;
        let mut deleted = HashSet::new();
        let mut origin = None;
        if let Some(edit) = edit {
            let (id, revision) = match &edit {
                RelationEdit::Update { id, revision, .. }
                | RelationEdit::Remove { id, revision } => (*id, *revision),
            };
            let old = editable(self, id, revision)?;
            if analyzing.contains(id) {
                return Err(Error::Changed);
            }
            origin = Some(id);
            deleted.extend(old.objects.iter().map(|o| string(&o["id"]).to_owned()));
            match edit {
                RelationEdit::Update {
                    patch, new_types, ..
                } => {
                    let next = Self::edited_entry(old, patch)?;
                    next.validate()?;
                    for o in &next.objects {
                        deleted.remove(string(&o["id"]));
                    }
                    settings = self.new_relation_types(&next, new_types)?;
                    candidate = Some(next);
                }
                RelationEdit::Remove { .. } => {
                    tombstone = Some((id, Self::deleted_entry(old)?));
                }
            }
        }
        let mut entries = self
            .entries()
            .into_iter()
            .filter_map(|e| {
                if Some(e.id.as_str()) == origin {
                    candidate.as_ref()
                } else {
                    Some(e)
                }
            })
            .collect::<Vec<_>>();
        let existing_count = entries.len();
        entries.extend(&related);
        let removal = Removal::new(&entries, pairs, deleted);
        let mut changes = Vec::new();
        let mut last = None;
        for &entry in &entries[..existing_count] {
            let mut next = match removal.apply(entry) {
                Cow::Borrowed(item) if Some(item.id.as_str()) != origin => continue,
                other => other.into_owned(),
            };
            let previous = self.get(&entry.id).ok_or(Error::Changed)?;
            editable(self, &entry.id, previous.updated_at)?;
            if analyzing.contains(&entry.id) {
                return Err(Error::Changed);
            }
            next.updated_at = now().max(previous.updated_at + 1);
            next.validate()?;
            if Some(entry.id.as_str()) == origin {
                last = Some(next)
            } else {
                changes.push(next)
            }
        }
        let mut related_changes = Vec::new();
        for (index, entry) in related.iter().enumerate() {
            if let Cow::Owned(mut next) = removal.apply(entry) {
                next.updated_at = now().max(entry.updated_at + 1);
                next.validate()?;
                related_changes.push((index, next));
            }
        }
        let related_edits = related_changes.len();
        for (index, next) in related_changes {
            related[index] = next;
        }
        changes.extend(last);
        if changes.is_empty() && tombstone.is_none() {
            return Ok(());
        }
        if let Some(id) = origin
            && self.original_version(id).is_none()
            && (tombstone.is_some()
                || self
                    .get(id)
                    .is_some_and(|e| e.objects.iter().any(|o| o["file"].is_object())))
        {
            self.storage.recording_files(id)?;
        }
        // Inline drafts are only supplied for ordinary object updates.
        debug_assert!(related.is_empty() || (tombstone.is_none() && settings.is_none()));
        self.write_entry_batch(&changes, |lib| {
            if let Some((id, value)) = &mut tombstone {
                lib.write_deletion(id, value)?;
            }
            if let Some(settings) = settings {
                lib.update_settings(settings)?;
            }
            lib.write_related_entries(related)
        })?;
        let mut cleanup = None;
        self.revision += (changes.len() + related_edits) as u64;
        for entry in changes {
            let id = entry.id.clone();
            let old = self.entries.insert(id.clone(), entry.into());
            if Some(id.as_str()) == origin {
                cleanup = old;
            }
            self.refresh_transcript(&id);
        }
        if let Some((id, value)) = tombstone {
            return self.publish_deletion(id, value);
        }
        if self.settings["markdownObjects"] == true {
            self.refresh_markdown();
        }
        if let Some(old) = cleanup {
            self.remove_unused_attachments(&old, &self.entries[&old.id])?;
        }
        Ok(())
    }

    pub fn remove_object_checked(
        &mut self,
        entry_id: &str,
        revision: i64,
        id: &str,
        analyzing: &HashSet<String>,
    ) -> Result<()> {
        let e = editable(self, entry_id, revision)?;
        if !e.objects.iter().any(|o| o["id"] == id) {
            return Err(Error::NotFound);
        }
        let edit = if extra(e, "objectRecord") == true {
            RelationEdit::Remove {
                id: entry_id,
                revision,
            }
        } else {
            let remaining = e
                .objects
                .iter()
                .filter(|o| o["id"] != id)
                .collect::<Vec<_>>();
            RelationEdit::Update {
                id: entry_id,
                revision,
                patch: json!({"objects":remaining}),
                new_types: &[],
            }
        };
        self.unlink_relations(&[], analyzing, Some(edit))
    }
}
