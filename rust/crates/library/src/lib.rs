//! Native implementation of the Resona v1 library and archive formats.
//! Opening a reference library is read-only. Only a writer may repair interrupted
//! recordings, write mirrors or mutate files, including encrypted files.

pub mod crypto;
mod entry;
mod media;
mod mirrors;
pub mod objects;
mod preferences;
mod preview;
pub mod providers;
mod storage;
pub mod sync;
mod topic;

pub use entry::{Entry, Segment, Track};
use entry::{MAX_SAFE, now, uuid};
pub use media::{
    AttachmentSource, AttachmentWriter, AudioSource, MarkdownAttachment, PendingMarkdown,
};
pub use objects::valid_recording_mentions;
pub use preferences::{SPEECH_LANGUAGES, tinyasr_languages, valid_speech_languages};
#[cfg(feature = "test-channel")]
pub use preview::{OriginalArchive, select_preview, selected_preview};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
pub use storage::Keychain;
#[cfg(target_os = "macos")]
pub use storage::MacKeychain;
use storage::Storage;
#[cfg(windows)]
pub use storage::WindowsKeychain;
pub use storage::{ImportSource, library_destination, library_location, read_marker};
pub use topic::{normalized as normalize_topic_text, valid as topic_valid};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid library data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Invalid library file, path or interrupted conversion")]
    Inconsistent,
    #[error("This library needs a format update in Resona 0.2.5 before import")]
    LegacyImport,
    #[error("The selected source does not match the current imported copy")]
    UnrelatedImport,
    #[error("Could not create an import folder in Documents")]
    ImportDestination,
    #[error("Could not import the installed speech models")]
    ModelImport,
    #[error("Invalid entry")]
    InvalidEntry,
    #[error("Entry does not exist")]
    NotFound,
    #[error("The library is read-only")]
    ReadOnly,
    #[error("The library is already open for writing in another profile")]
    InUse,
    #[error("The library has changed on disk")]
    Changed,
    #[error("A library key or recovery password is required")]
    Locked,
    #[error("Incorrect password or damaged encrypted data")]
    Authentication,
    #[error("Secure random generator unavailable")]
    Random,
    #[error("Invalid sync archive")]
    InvalidArchive,
    #[error("Archive encryption mode mismatch")]
    EncryptionMismatch,
    #[error("Invalid sync destination or connection failure")]
    Connection,
    #[error("GitHub repository must be private")]
    NotPrivate,
    #[error("Sync HTTP status {0}")]
    Http(u16),
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Library {
    storage: Storage,
    preview: Option<Box<preview::Preview>>,
    #[cfg(feature = "test-channel")]
    test_unlock: Option<preview::TestUnlock>,
    digests: media::AudioDigests,
    entries: BTreeMap<String, Arc<Entry>>,
    deleted: BTreeMap<String, Value>,
    // Vault.store lists existing records by filename, then appends new UUIDs
    // in creation order. Deleting a record retains its slot in that order.
    appended: indexmap::IndexSet<String>,
    settings: Value,
    transcript_errors: BTreeSet<String>,
    markdown_error: bool,
    revision: u64,
    // Local preference writes that did not touch entries or media. Sync may
    // rebase these per field, without weakening the guard on content changes.
    preference_edits: u64,
    // Capturing and finalizing an unpublished recording never changes a
    // version in the outgoing snapshot. Keep the public UI revision advancing.
    draft_edits: u64,
    // Single-record edits can be checked against the exact shared entries
    // seen by a transfer. Batch changes, deletions and published media cannot.
    entry_edits: u64,
}

impl Library {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Self::load(Storage::open(root.as_ref(), false, None)?)
    }

    /// The caller must own the profile exclusively, as in desktop/library-ownership.ts.
    pub fn open_writable(root: impl AsRef<Path>) -> Result<Self> {
        Self::load(Storage::open(root.as_ref(), true, None)?)
    }

    pub fn open_with_password(root: impl AsRef<Path>, password: &str) -> Result<Self> {
        Self::load(Storage::open(root.as_ref(), false, Some(password))?)
    }

    pub fn open_writable_with_password(root: impl AsRef<Path>, password: &str) -> Result<Self> {
        Self::load(Storage::open(root.as_ref(), true, Some(password))?)
    }

    fn load(storage: Storage) -> Result<Self> {
        Self::load_into(storage, BTreeMap::new(), None)
    }

    fn load_into(
        mut storage: Storage,
        mut entries: BTreeMap<String, Arc<Entry>>,
        preview: Option<Box<preview::Preview>>,
    ) -> Result<Self> {
        let mut deleted = BTreeMap::new();
        let mut settings = json!({});
        let names = storage.metadata()?;
        let mut first_run = !storage.encrypted();
        for name in names {
            if name == "settings" {
                first_run = false;
                settings = storage.read_json(&name)?;
                if !settings.is_object() {
                    return Err(Error::Inconsistent);
                }
            } else if uuid(&name) {
                first_run = false;
                let mut value = storage.read_json(&name)?;
                if let Some(overlay) = &preview {
                    let original = value
                        .as_object_mut()
                        .ok_or(Error::InvalidEntry)?
                        .remove("originalVersion");
                    if original != overlay.versions.get(&name).copied().map(Value::from) {
                        continue;
                    }
                }
                if value["id"] != name
                    || !value["updatedAt"]
                        .as_i64()
                        .is_some_and(|t| (-MAX_SAFE..=MAX_SAFE).contains(&t))
                {
                    return Err(Error::InvalidEntry);
                }
                if value["deleted"] == true {
                    entries.remove(&name);
                    deleted.insert(name, value);
                } else {
                    let entry: Entry = serde_json::from_value(value)?;
                    entry.validate()?;
                    entries.insert(name, Arc::new(entry));
                }
            }
        }
        // Never start exporting an old library that did not opt in.
        if let Some(overlay) = &preview {
            settings = overlay.preferences(settings)?;
        } else if first_run {
            settings["markdownObjects"] = true.into();
        } else {
            preferences::restore(&mut settings);
        }
        let mut library = Self {
            storage,
            preview,
            #[cfg(feature = "test-channel")]
            test_unlock: None,
            digests: media::AudioDigests::default(),
            entries,
            deleted,
            appended: Default::default(),
            settings,
            transcript_errors: BTreeSet::new(),
            markdown_error: false,
            revision: 0,
            preference_edits: 0,
            draft_edits: 0,
            entry_edits: 0,
        };
        if library.storage.writable {
            // Validate the entire library before writing any recovery changes.
            let interrupted = library
                .entries
                .values()
                .filter(|e| matches!(e.status.as_str(), "recording" | "processing" | "importing"))
                .map(|entry| {
                    let recovered = Self::edited_entry(
                        entry,
                        json!({
                            "status":"pending",
                            "message":"Работа была прервана. Сохранены доступные фрагменты."
                        }),
                    )?;
                    recovered.validate()?;
                    Ok(recovered)
                })
                .collect::<Result<Vec<_>>>()?;
            for entry in interrupted {
                library.write_entry(&entry)?;
                library.entries.insert(entry.id.clone(), Arc::new(entry));
                library.revision += 1;
            }
            // Rebuild derived copies from the recovered library as a whole.
            library.refresh_mirrors();
        }
        Ok(library)
    }

    pub fn root(&self) -> &Path {
        &self.storage.root
    }
    pub fn encrypted(&self) -> bool {
        self.storage.encrypted()
    }
    pub fn recovered(&self) -> bool {
        self.storage.recovered
    }

    fn snapshot(&self) -> Result<Library> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        Ok(self.read_snapshot())
    }

    /// Share recording contents with a background reader. A reader cannot
    /// acquire the writer lease, repair media or modify a Test overlay.
    pub fn read_snapshot(&self) -> Library {
        Self {
            storage: self.storage.reader(),
            preview: self.preview.as_ref().map(|p| {
                Box::new(preview::Preview {
                    media: p.media.reader(),
                    versions: p.versions.clone(),
                    base: p.base.clone(),
                    #[cfg(feature = "test-channel")]
                    archive: p.archive.clone(),
                })
            }),
            #[cfg(feature = "test-channel")]
            test_unlock: None,
            digests: self.digests.clone(),
            entries: self.entries.clone(),
            deleted: self.deleted.clone(),
            appended: self.appended.clone(),
            settings: self.settings.clone(),
            transcript_errors: self.transcript_errors.clone(),
            markdown_error: self.markdown_error,
            revision: self.revision,
            preference_edits: self.preference_edits,
            draft_edits: self.draft_edits,
            entry_edits: self.entry_edits,
        }
    }

    /// Move the single writer to an exclusive storage job while retaining a
    /// read-only UI view. Return the writer even when the job reports an error.
    pub fn take_writer(&mut self) -> Result<Library> {
        let reader = self.snapshot()?;
        Ok(std::mem::replace(self, reader))
    }
    pub fn is_writable(&self) -> bool {
        self.storage.writable
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn content_revision(&self) -> u64 {
        self.revision - self.preference_edits - self.draft_edits - self.entry_edits
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn shared_entries(&self) -> Vec<Arc<Entry>> {
        self.entries.values().cloned().collect()
    }
    pub fn has_searchable_entries(&self) -> bool {
        self.entries.values().any(|entry| {
            entry.extra.get("objectRecord") != Some(&Value::Bool(true))
                || entry
                    .objects
                    .iter()
                    .any(|topic| objects::topic_enabled(&self.settings, topic))
        })
    }
    pub fn entries(&self) -> Vec<&Entry> {
        let mut entries: Vec<_> = self.entries.values().map(Arc::as_ref).collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.created_at));
        entries
    }
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.get(id).map(Arc::as_ref)
    }
    pub fn settings(&self) -> &Value {
        &self.settings
    }
    pub fn transcript_error(&self) -> bool {
        !self.transcript_errors.is_empty()
    }
    pub fn markdown_error(&self) -> bool {
        self.markdown_error
    }

    fn digest_name(period: &str) -> Result<&'static str> {
        match period {
            "daily" => Ok("digest-daily"),
            "weekly" => Ok("digest-weekly"),
            _ => Err(Error::Inconsistent),
        }
    }

    pub fn last_digest(&mut self, period: &str) -> Result<Option<String>> {
        self.ensure_primary()?;
        self.storage.assert_current()?;
        let name = Self::digest_name(period)?;
        if storage::file(&self.storage.path(name))?.is_none() {
            return Ok(None);
        }
        let key = self.storage.read_json(name)?;
        Ok(key["key"].as_str().map(str::to_owned))
    }

    pub fn complete_digest(&mut self, period: &str, key: &str) -> Result<()> {
        self.ensure_primary()?;
        let name = Self::digest_name(period)?;
        self.storage.write_digest(name, key)
    }

    fn write_entry(&mut self, entry: &Entry) -> Result<()> {
        if let Some(original) = self.original_version(&entry.id) {
            let mut value = serde_json::to_value(entry)?;
            value["originalVersion"] = original.into();
            self.storage.write_json(&entry.id, &value)
        } else {
            self.storage.write_json(&entry.id, entry)
        }
    }

    pub fn put(&mut self, entry: Entry) -> Result<()> {
        self.storage.assert_writable()?;
        entry.validate()?;
        let id = entry.id.clone();
        self.write_entry(&entry)?;
        let old = self.entries.insert(id.clone(), Arc::new(entry));
        let inserted = self.deleted.remove(&id).is_none() && old.is_none();
        if inserted {
            self.appended.insert(id.clone());
        }
        self.revision += 1;
        let new = &self.entries[&id];
        if (inserted && new.status == "recording")
            || old.as_ref().is_some_and(|e| e.status == "recording")
        {
            self.draft_edits += 1;
        } else if old.is_some() {
            self.entry_edits += 1;
        }
        let refresh = self.settings["markdownObjects"] == true
            && new.status != "recording"
            && (!new.objects.is_empty() || old.as_ref().is_some_and(|e| !e.objects.is_empty()))
            && old
                .as_ref()
                .is_none_or(|e| e.objects != new.objects || e.status == "recording");
        if let Some(old) = old {
            self.remove_unused_attachments(&old, new)?;
        }
        if refresh {
            self.refresh_markdown()
        }
        self.refresh_transcript(&id);
        Ok(())
    }

    /// Add new entry metadata as one catalog update. The caller supplies the IDs.
    /// Existing entries and tombstones cannot be replaced. A write error rolls
    /// back the earlier files. If cleanup itself fails, report its error.
    /// The catalog is published only after every write succeeds.
    pub fn put_new_entries(&mut self, entries: Vec<Entry>) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        self.write_new_entries(entries)
    }

    fn write_new_entries(&mut self, entries: Vec<Entry>) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut ids = BTreeSet::new();
        for entry in &entries {
            entry.validate()?;
            if !ids.insert(&entry.id)
                || self.entries.contains_key(&entry.id)
                || self.deleted.contains_key(&entry.id)
            {
                return Err(Error::Changed);
            }
        }
        for (i, entry) in entries.iter().enumerate() {
            if let Err(mut error) = self.storage.write_json(&entry.id, entry) {
                // These entries have never been visible in the catalog or in a
                // sync snapshot. Local rollback must not add tombstones.
                for previous in entries[..i].iter().rev() {
                    if let Err(rollback) = self.storage.remove_json(&previous.id) {
                        error = rollback;
                    }
                }
                return Err(error);
            }
        }

        let refresh_markdown = self.settings["markdownObjects"] == true
            && entries
                .iter()
                .any(|entry| entry.status != "recording" && !entry.objects.is_empty());
        let ids = entries
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        for entry in entries {
            self.appended.insert(entry.id.clone());
            self.entries.insert(entry.id.clone(), entry.into());
        }
        self.revision += 1;
        if refresh_markdown {
            self.refresh_markdown();
        }
        for id in ids {
            self.refresh_transcript(&id);
        }
        Ok(())
    }

    fn remove_unused_attachments(&self, old: &Entry, new: &Entry) -> Result<()> {
        if self.original_version(&old.id).is_none() {
            for object in &old.objects {
                if let Some(file) = object["file"]["id"].as_str()
                    && !new.objects.iter().any(|o| o["file"]["id"] == file)
                {
                    self.storage.remove_attachment(&old.id, file)?;
                }
            }
        }
        Ok(())
    }

    pub fn update(&mut self, id: &str, patch: Value) -> Result<()> {
        self.storage.assert_writable()?;
        let old = self.get(id).ok_or(Error::NotFound)?;
        self.put(Self::edited_entry(old, patch)?)
    }

    fn edited_entry(old: &Entry, patch: Value) -> Result<Entry> {
        let id = old.id.as_str();
        let Value::Object(patch) = patch else {
            return Err(Error::InvalidEntry);
        };
        let mut value = serde_json::to_value(old)?;
        let objects_changed = patch.contains_key("objects") && old.status != "recording";
        let map = value.as_object_mut().ok_or(Error::InvalidEntry)?;
        // RecordingDetails.edit clears marks with JS undefined. A null in
        // this patch is absence on disk, never a nullable marks array.
        let clear_marks = patch.contains_key("recordingNotes")
            && patch.get("recordingMentions") == Some(&Value::Null);
        map.extend(patch);
        if clear_marks {
            map.remove("recordingMentions");
        }
        let updated = now().max(old.updated_at + 1);
        value["id"] = id.into();
        value["updatedAt"] = updated.into();
        if objects_changed {
            let objects = value["objects"].as_array().ok_or(Error::InvalidEntry)?;
            let removed: Vec<_> = old
                .objects
                .iter()
                .filter(|o| !objects.iter().any(|n| n["id"] == o["id"]))
                .collect();
            if !removed.is_empty() {
                let mut snapshots = old
                    .extra
                    .get("syncDeletedObjects")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                snapshots.extend(
                    removed
                        .iter()
                        .map(|o| json!({"object":o,"deletedAt":updated})),
                );
                value["syncDeletedObjects"] = snapshots.into();
            }
        }
        Ok(serde_json::from_value(value)?)
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.storage.assert_writable()?;
        let old = self.get(id).ok_or(Error::NotFound)?;
        self.commit_deletion(id, Self::deleted_entry(old)?)
    }

    fn deleted_entry(old: &Entry) -> Result<Value> {
        let id = old.id.as_str();
        let updated = now().max(old.updated_at + 1);
        if updated > MAX_SAFE {
            return Err(Error::InvalidEntry);
        }
        let mut value = json!({"id":id,"deleted":true,"updatedAt":updated});
        let mut snapshots = old
            .extra
            .get("syncDeletedObjects")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if old.extra.get("objectRecord") == Some(&Value::Bool(true)) {
            value["objectRecord"] = true.into();
            snapshots.extend(
                old.objects
                    .iter()
                    .map(|o| json!({"object":o,"deletedAt":updated})),
            );
        }
        if let Some(source) = old.extra.get("syncConflictOf") {
            value["syncConflictOf"] = source.clone()
        }
        if !snapshots.is_empty() {
            value["syncDeletedObjects"] = snapshots.into()
        }
        Ok(value)
    }

    fn commit_deletion(&mut self, id: &str, mut value: Value) -> Result<()> {
        self.write_deletion(id, &mut value)?;
        self.publish_deletion(id, value)
    }

    fn write_deletion(&mut self, id: &str, value: &mut Value) -> Result<()> {
        if let Some(original) = self.original_version(id) {
            value["originalVersion"] = original.into()
        }
        self.storage.write_json(id, value)
    }

    fn index_deletion(&mut self, id: &str, value: Value) {
        let prior = self.deleted.insert(id.into(), value);
        if self.entries.remove(id).is_none() && prior.is_none() {
            self.appended.insert(id.into());
        }
        self.digests.remove_recording(id);
        self.transcript_errors.remove(id);
    }

    fn publish_deletion(&mut self, id: &str, value: Value) -> Result<()> {
        self.index_deletion(id, value);
        self.revision += 1;
        if self.settings["markdownObjects"] == true {
            self.refresh_markdown()
        }
        self.storage.remove_recording(id)
    }

    /// Unpublished drafts are local only. Do not send a deletion to sync.
    pub fn discard_draft(&mut self, id: &str) -> Result<()> {
        self.storage.assert_writable()?;
        let old = self.get(id).ok_or(Error::NotFound)?;
        if !matches!(old.status.as_str(), "recording" | "importing") {
            return Err(Error::InvalidEntry);
        }
        let recording = old.status == "recording";
        self.storage.remove_recording(id)?;
        self.digests.remove_recording(id);
        self.storage.remove_json(id)?;
        if recording {
            self.draft_edits += 1;
        }
        self.entries.remove(id);
        self.appended.shift_remove(id);
        self.revision += 1;
        Ok(())
    }
}
