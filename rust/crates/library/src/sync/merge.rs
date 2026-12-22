use super::{canonical, revision, timestamp};
use crate::{Error, Result, crypto::hash, entry::uuid};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone)]
pub(super) struct Chunk {
    pub digest: String,
    pub source: Source,
}
#[derive(Clone)]
pub(super) enum Source {
    Local(String),
    Remote(String),
}

pub(super) type Files = IndexMap<String, Chunk>;
pub(super) type Versions = IndexMap<String, Version>;

#[derive(Clone)]
pub(super) struct Version {
    pub item: Value,
    pub revision: String,
    pub audio: Files,
    pub local_copy: Option<String>,
}

impl Version {
    pub fn new(item: Value, audio: Files) -> Self {
        Self {
            revision: revision(&item),
            item,
            audio,
            local_copy: None,
        }
    }

    pub fn changed_from(&self, other: Option<&Self>) -> bool {
        other.is_none_or(|o| {
            self.revision != o.revision
                || self.audio.len() != o.audio.len()
                || self
                    .audio
                    .iter()
                    .any(|(name, file)| o.audio.get(name).is_none_or(|c| c.digest != file.digest))
        })
    }
}

fn audio_identity(files: &Files) -> String {
    let mut list = files
        .iter()
        .map(|(name, c)| (name, &c.digest))
        .collect::<Vec<_>>();
    list.sort_unstable();
    serde_json::to_string(&list).unwrap()
}

fn conflict_id(id: &str, rev: &str, identity: &str, attempt: usize) -> String {
    let hex = hash(canonical(&json!([
        "Resona conflict v1",
        id,
        rev,
        identity,
        attempt
    ])));
    format!(
        "{}-{}-8{}-8{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn merge_versions(
    local: &Versions,
    remote: &Versions,
    base: &BTreeMap<String, String>,
) -> Versions {
    let mut merged = remote.clone();
    for (id, left) in local {
        let Some(right) = remote.get(id) else {
            merged.insert(id.clone(), left.clone());
            continue;
        };
        let mut audio = right.audio.clone();
        let mut collision = false;
        for (name, file) in &left.audio {
            match audio.get(name) {
                Some(original) => collision |= original.digest != file.digest,
                None => {
                    audio.insert(name.clone(), file.clone());
                }
            }
        }
        let prior = base.get(id);
        let left_changed = prior != Some(&left.revision);
        let right_changed = prior != Some(&right.revision);
        let conflict = left.revision != right.revision && left_changed && right_changed;
        if !conflict && !collision {
            let item = if left_changed && !right_changed {
                left
            } else {
                right
            };
            merged.insert(
                id.clone(),
                Version {
                    audio,
                    ..item.clone()
                },
            );
            continue;
        }
        // Identical data on any two machines must generate the same conflict
        // UUID. Do not use wall clock, insertion order, or a random UUID here.
        let left_first = if (left.item["deleted"] == true) != (right.item["deleted"] == true) {
            left.item["deleted"] == true
        } else if left.revision == right.revision {
            audio_identity(&left.audio) < audio_identity(&right.audio)
        } else {
            left.revision < right.revision
        };
        let (winner, other) = if left_first {
            (left, right)
        } else {
            (right, left)
        };
        let mut files = audio.clone();
        for (name, chunk) in &winner.audio {
            if files.get(name).is_none_or(|c| c.digest != chunk.digest) {
                files.insert(name.clone(), chunk.clone());
            }
        }
        merged.insert(
            id.clone(),
            Version {
                audio: files,
                ..winner.clone()
            },
        );
        if other.item["deleted"] == true {
            continue;
        }
        let other_files = if collision { &other.audio } else { &audio };
        let identity = audio_identity(other_files);
        for attempt in 0.. {
            let copy_id = conflict_id(id, &other.revision, &identity, attempt);
            let mut item = other.item.clone();
            item["id"] = copy_id.clone().into();
            item["syncConflictOf"] = id.clone().into();
            let copy = Version::new(item, other_files.clone());
            if [local.get(&copy_id), merged.get(&copy_id)]
                .into_iter()
                .flatten()
                .any(|v| v.revision != copy.revision)
            {
                continue;
            }
            let saved = merged.entry(copy_id).or_insert(copy);
            if !left_first {
                saved.local_copy = Some(id.clone())
            }
            break;
        }
    }
    merged
}

fn source_id(item: &Value) -> &str {
    item["syncConflictOf"]
        .as_str()
        .filter(|s| uuid(s))
        .unwrap_or_else(|| item["id"].as_str().unwrap())
}

fn add(archive: &mut HashMap<String, Value>, value: Value) -> Result<()> {
    let Some(id) = value["entryId"].as_str() else {
        return Err(Error::InvalidArchive);
    };
    if !uuid(id)
        || !timestamp(&value["deletedAt"])
        || value["object"]["id"].as_str().is_none_or(str::is_empty)
    {
        return Err(Error::InvalidArchive);
    }
    let key = canonical(&json!([id, value["object"]]));
    if archive
        .get(&key)
        .is_none_or(|o| o["deletedAt"].as_i64() < value["deletedAt"].as_i64())
    {
        archive.insert(key, value);
    }
    Ok(())
}

pub(super) fn merge(
    local: &Versions,
    remote: &Versions,
    base: &BTreeMap<String, String>,
    saved: &[Value],
) -> Result<(Versions, Vec<Value>)> {
    if base.keys().any(|id| !remote.contains_key(id)) {
        return Err(Error::Changed);
    }
    let mut merged = merge_versions(local, remote, base);
    let mut archive = HashMap::new();
    for value in saved {
        add(&mut archive, value.clone())?
    }
    for v in local.values().chain(remote.values()) {
        if let Some(values) = v.item.get("syncDeletedObjects") {
            for snapshot in values.as_array().ok_or(Error::InvalidArchive)? {
                let mut value = snapshot.clone();
                let fields = value.as_object_mut().ok_or(Error::InvalidArchive)?;
                fields.insert("entryId".into(), source_id(&v.item).into());
                add(&mut archive, value)?;
            }
        }
    }
    if archive.is_empty() {
        return Ok((merged, vec![]));
    }
    // A deletion snapshots each concurrent variant, including edits made on
    // other devices. Keep the snapshots in the v1 entries for older readers.
    let mut removed = HashMap::new();
    for o in archive.values() {
        let key = (
            o["entryId"].as_str().unwrap().to_string(),
            o["object"]["id"].as_str().unwrap().to_string(),
        );
        let deleted = o["deletedAt"].as_i64().unwrap();
        let prior = removed.entry(key).or_insert(deleted);
        *prior = (*prior).max(deleted);
    }
    for v in local.values().chain(remote.values()) {
        let id = source_id(&v.item);
        for object in v.item["objects"].as_array().into_iter().flatten() {
            if let Some(deleted) =
                removed.get(&(id.into(), object["id"].as_str().unwrap_or("").into()))
            {
                add(
                    &mut archive,
                    json!({"entryId":id,"object":object,"deletedAt":deleted}),
                )?;
            }
        }
    }
    let mut sorted = archive.into_iter().collect::<Vec<_>>();
    sorted.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    let archive: Vec<_> = sorted.into_iter().map(|(_, value)| value).collect();
    let mut by_entry = HashMap::<&str, Vec<_>>::new();
    for o in &archive {
        by_entry
            .entry(o["entryId"].as_str().unwrap())
            .or_default()
            .push(json!({"object":o["object"],"deletedAt":o["deletedAt"]}));
    }
    for v in merged.values_mut() {
        let Some(snapshots) = by_entry.get(source_id(&v.item)) else {
            continue;
        };
        let ids: HashSet<_> = snapshots
            .iter()
            .filter_map(|s| s["object"]["id"].as_str())
            .collect();
        if let Some(objects) = v.item.get_mut("objects").and_then(Value::as_array_mut) {
            objects.retain(|o| o["id"].as_str().is_none_or(|id| !ids.contains(id)));
        }
        if v.item["objectRecord"] == true && v.item["objects"].as_array().is_some_and(Vec::is_empty)
        {
            v.item["deleted"] = true.into();
        }
        v.item["syncDeletedObjects"] = snapshots.clone().into();
        v.revision = revision(&v.item);
    }
    Ok((merged, archive))
}
