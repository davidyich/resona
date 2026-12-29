//! Updating preferences and the entries whose schema depends on them.
use crate::{Entry, Error, Library, Result, entry::now, providers};
use serde_json::{Value, json};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

pub(crate) const TINYASR_LANGUAGES: &[&str] = &[
    "inherit", "auto", "ru", "en", "uk", "ru,en", "en,uk", "ru,uk",
];

/// Canonical order keeps a selection stable across click order and sync.
pub const SPEECH_LANGUAGES: [&str; 6] = ["ru", "en", "uk", "zh", "es", "pt"];

pub fn valid_speech_languages(selection: &str) -> bool {
    let mut remaining = SPEECH_LANGUAGES.into_iter();
    selection == "auto"
        || selection
            .split(',')
            .all(|code| remaining.any(|item| item == code))
}

/// Older libraries have only the shared speech language.
pub fn tinyasr_languages(settings: &Value) -> &'static str {
    let value = settings["tinyasrLanguages"].as_str();
    TINYASR_LANGUAGES
        .iter()
        .copied()
        .find(|&code| Some(code) == value)
        .unwrap_or("inherit")
}

pub(super) const SECTIONS: &[&str] = &[
    "all",
    "dictation",
    "calendar",
    "tasks",
    "objects",
    "vocabulary",
];
const PROVIDER_FIELDS: &[&str] = &[
    "provider",
    "models",
    "assistantProvider",
    "assistantModel",
    "assistantModels",
];

// Keep unrecognized fields, including nested fields on schedules and model maps.
// Arrays represent complete ordered lists, so a replacement can remove items.
fn merge(target: &mut Value, input: Value) {
    if let Value::Object(current) = target
        && let Value::Object(fields) = input
    {
        for (key, value) in fields {
            if let Some(old) = current.get_mut(&key) {
                merge(old, value);
            } else {
                current.insert(key, value);
            }
        }
    } else {
        *target = input;
    }
}

/// Migrate saved settings in memory. Do not write defaults on open and do not
/// turn on Markdown export when an older library has no such preference.
pub(super) fn restore(p: &mut Value) {
    for (model, chosen) in [
        ("meeting", "meetingChosen"),
        ("dictation", "dictationChosen"),
    ] {
        if p[chosen].is_null()
            && let Some(id) = p[model].as_str()
        {
            p[chosen] = (!id.is_empty()).into();
        }
    }
    if p.get("dictationInsertion").is_some() && p["dictationInsertion"] != "animated" {
        p["dictationInsertion"] = "instant".into();
    }
    if let Some(saved) = p.get("sectionOrder") {
        let mut order = Vec::new();
        for id in saved
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(SECTIONS.iter().copied())
        {
            if SECTIONS.contains(&id) && !order.contains(&id) {
                order.push(id);
            }
        }
        p["sectionOrder"] = json!(order);
    }
    if PROVIDER_FIELDS.iter().any(|&field| p.get(field).is_some()) {
        let normalized = providers::provider_preferences(p, &Value::Null);
        merge(p, normalized);
    }
    if p.get("taskStatuses")
        .is_some_and(|v| !v.as_array().is_some_and(|s| valid_statuses(s)))
    {
        p["taskStatuses"] = json!([]);
    }
}

pub(super) fn valid_statuses(list: &[Value]) -> bool {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    list.len() <= 32
        && list.iter().all(|v| {
            let (Some(id), Some(name)) = (v["id"].as_str(), v["name"].as_str()) else {
                return false;
            };
            let trimmed = name.trim_matches(crate::topic::js_space);
            !matches!(id, "" | "todo" | "active" | "done")
                && id.encode_utf16().count() <= 128
                && ids.insert(id)
                && !trimmed.is_empty()
                && name.encode_utf16().count() <= 128
                && names.insert(trimmed.nfkc().collect::<String>().to_lowercase())
        })
}

impl Library {
    pub fn update_settings(&mut self, patch: Value) -> Result<()> {
        let changes = if let Some(statuses) = patch.get("taskStatuses") {
            let statuses = statuses
                .as_array()
                .filter(|s| valid_statuses(s))
                .ok_or(Error::Inconsistent)?;
            self.reassign_tasks(statuses)?
        } else {
            Vec::new()
        };
        self.update_settings_and_entries(patch, changes)
    }

    // Like Vault.settings, removing a local column moves all of its tasks to
    // "active" in one revision per affected record. Sync applies its own records.
    fn reassign_tasks(&self, statuses: &[Value]) -> Result<Vec<Entry>> {
        let removed: HashSet<_> = self.settings["taskStatuses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["id"].as_str())
            .filter(|&id| !statuses.iter().any(|s| s["id"] == id))
            .collect();
        if removed.is_empty() {
            return Ok(vec![]);
        }
        let affected = |o: &Value| {
            o["type"] == "task" && o["status"].as_str().is_some_and(|id| removed.contains(id))
        };
        self.entries
            .values()
            .filter(|e| e.objects.iter().any(affected))
            .map(|e| {
                let mut next = e.as_ref().clone();
                for o in next.objects.iter_mut().filter(|o| affected(o)) {
                    o["status"] = "active".into();
                    o["done"] = false.into();
                    o["inProgress"] = true.into();
                }
                next.updated_at = now().max(e.updated_at + 1);
                next.validate()?;
                Ok(next)
            })
            .collect()
    }

    pub(super) fn update_settings_and_entries(
        &mut self,
        patch: Value,
        changes: Vec<Entry>,
    ) -> Result<()> {
        self.update_settings_and_records(patch, changes, Vec::new())
    }

    pub(super) fn update_settings_and_records(
        &mut self,
        mut patch: Value,
        changes: Vec<Entry>,
        mut deletions: Vec<(String, Value)>,
    ) -> Result<()> {
        self.storage.assert_writable()?;
        if !patch.is_object() {
            return Err(Error::Inconsistent);
        }
        if PROVIDER_FIELDS
            .iter()
            .any(|&field| patch.get(field).is_some())
        {
            let normalized = providers::provider_preferences(&self.settings, &patch);
            merge(&mut patch, normalized);
        }
        let mut next = self.settings.clone();
        merge(&mut next, patch);
        if self.encrypted()
            && next["markdownObjects"] == true
            && self.settings["markdownObjects"] != true
        {
            return Err(Error::Inconsistent);
        }
        let delta = self
            .preview
            .as_ref()
            .map(|overlay| overlay.delta(&mut next))
            .transpose()?;
        for (id, _) in &deletions {
            self.storage.recording_files(id)?;
        }
        self.write_metadata_batch(&changes, &mut deletions, |lib| {
            lib.storage
                .write_json("settings", delta.as_ref().unwrap_or(&next))
        })?;
        let refresh = next["markdownObjects"] != self.settings["markdownObjects"]
            || self.markdown_error
            || ((!changes.is_empty() || !deletions.is_empty()) && next["markdownObjects"] == true);
        self.settings = next;
        if changes.is_empty() && deletions.is_empty() {
            self.preference_edits += 1;
        }
        for e in changes {
            let id = e.id.clone();
            let previous = self.entries.insert(id.clone(), e.into());
            if previous.is_some_and(|old| {
                old.notes != self.entries[&id].notes
                    || old.recording_notes != self.entries[&id].recording_notes
            }) {
                self.refresh_transcript(&id);
            }
        }
        let mut removed = Vec::with_capacity(deletions.len());
        for (id, tombstone) in deletions {
            self.index_deletion(&id, tombstone);
            removed.push(id);
        }
        self.revision += 1;
        if refresh {
            self.refresh_markdown()
        }
        for id in removed {
            self.storage.remove_recording(&id)?;
        }
        Ok(())
    }

    /// Keep the previous index intact until all reversible metadata writes
    /// and the last settings or tombstone write succeed.
    pub(super) fn write_entry_batch(
        &mut self,
        changes: &[Entry],
        finish: impl FnOnce(&mut Library) -> Result<()>,
    ) -> Result<()> {
        self.write_metadata_batch(changes, &mut [], finish)
    }

    fn write_metadata_batch(
        &mut self,
        changes: &[Entry],
        deletions: &mut [(String, Value)],
        finish: impl FnOnce(&mut Library) -> Result<()>,
    ) -> Result<()> {
        let mut written = Vec::with_capacity(changes.len() + deletions.len());
        let result = changes
            .iter()
            .try_for_each(|e| {
                // In Test, the prior value may live solely in the source.
                // Rewriting that value during rollback would create a new override.
                let first_overlay = self.original_version(&e.id).is_some()
                    && crate::storage::file(&self.storage.path(&e.id))?.is_none();
                self.write_entry(e)?;
                written.push((&e.id, first_overlay));
                Ok(())
            })
            .and_then(|_| {
                for (id, tombstone) in deletions {
                    let first_overlay = self.original_version(id).is_some()
                        && crate::storage::file(&self.storage.path(id))?.is_none();
                    self.write_deletion(id, tombstone)?;
                    written.push((&*id, first_overlay));
                }
                finish(self)
            });
        if let Err(error) = result {
            for (id, first_overlay) in written.into_iter().rev() {
                if first_overlay {
                    self.storage.remove_json(id)?;
                } else {
                    let old = self.entries.get(id).ok_or(Error::Changed)?.clone();
                    self.write_entry(&old)?;
                }
            }
            return Err(error);
        }
        Ok(())
    }
}
