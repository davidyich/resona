use super::{
    Audio, Manifest,
    merge::{Chunk, Files, Source, Version, Versions, merge},
    revision,
    settings::{apply, merge_settings, portable_settings, sanitize_settings},
};
use crate::{
    Entry, Error, Library, Result,
    crypto::{Envelope, Kind, hash},
    entry::audio_name,
    media::AudioDigests,
    storage::{Storage, atomic, file, persist_path},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::Write,
    sync::Arc,
};
use tempfile::{NamedTempFile, TempPath};

#[derive(Clone, Debug)]
pub struct Head {
    pub commit: String,
    pub tree: String,
    pub manifest: Option<String>,
}

/// Implementations verify the destination identity and Git blob hash, and
/// commit only when the server still has the exact head read before merging.
pub trait Transport {
    fn verify_connection(&mut self) -> Result<String>;
    fn head(&mut self, initialize: bool) -> Result<Option<Head>>;
    fn read_blob(&mut self, sha: &str) -> Result<Vec<u8>>;
    fn write_blob(&mut self, bytes: &[u8]) -> Result<String>;
    fn publish(&mut self, head: &Head, manifest: &str, objects: &[String]) -> Result<bool>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    New,
    Existing,
}

pub struct Options<'a> {
    pub encrypted: bool,
    pub passphrase: &'a str,
    pub audio: bool,
    pub mode: Mode,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Report {
    pub pushed: usize,
    pub pulled: usize,
}

#[derive(Default, Serialize, Deserialize, PartialEq, Eq)]
struct State {
    revisions: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<BTreeMap<String, String>>,
    // Future per-device state belongs only to this local history file.
    #[serde(flatten)]
    extra: serde_json::Map<String, Value>,
}

fn local_versions(lib: &mut Library, include_audio: bool) -> Result<Versions> {
    lib.storage.assert_current()?;
    let mut local = Versions::new();
    for (id, e) in &lib.entries {
        if e.status == "recording" {
            continue;
        }
        let mut audio = Files::new();
        if include_audio {
            for name in lib
                .storage
                .recording_files(id)?
                .into_iter()
                .filter(|n| audio_name(n))
            {
                let digest = lib.digests.digest(&lib.storage, id, &name)?;
                audio.insert(
                    name,
                    Chunk {
                        digest,
                        source: Source::Local(id.clone()),
                    },
                );
            }
        }
        local.insert(
            id.clone(),
            Version::new(serde_json::to_value(e.as_ref())?, audio),
        );
    }
    for (id, value) in &lib.deleted {
        local.insert(id.clone(), Version::new(value.clone(), Files::new()));
    }
    // Conflict copies are appended in local iteration order. B3 uses a single
    // ordered Map, so a tombstone must not move to the end of the manifest.
    if !lib.deleted.is_empty() || !lib.appended.is_empty() {
        local.sort_unstable_by(|a, _, b, _| {
            (lib.appended.get_index_of(a), a).cmp(&(lib.appended.get_index_of(b), b))
        });
    }
    Ok(local)
}

fn remote_versions(items: Vec<(Value, Vec<Audio>)>) -> Result<Versions> {
    let mut remote = Versions::new();
    for (item, files) in items {
        if item["deleted"] != true {
            let entry: Entry = serde_json::from_value(item.clone())?;
            entry.validate()?;
        }
        let audio = files
            .into_iter()
            .map(|Audio(name, digest, sha)| {
                (
                    name,
                    Chunk {
                        digest,
                        source: Source::Remote(sha),
                    },
                )
            })
            .collect();
        let id = item["id"]
            .as_str()
            .ok_or(Error::InvalidArchive)?
            .to_string();
        remote.insert(id, Version::new(item, audio));
    }
    Ok(remote)
}

fn check_orphans(
    lib: &Library,
    remote: &Versions,
    local: &Versions,
    include_audio: bool,
) -> Result<()> {
    for (id, version) in remote {
        if local.contains_key(id) {
            continue;
        }
        if let Some(entry) = lib.get(id) {
            if entry.status == "recording" {
                continue;
            }
            return Err(Error::Changed);
        }
        if !include_audio || version.item["deleted"] == true {
            continue;
        }
        for name in lib
            .storage
            .recording_files(id)?
            .into_iter()
            .filter(|n| audio_name(n))
        {
            let chunk = version.audio.get(&name).ok_or(Error::Changed)?;
            if hash(lib.read_audio(id, &name)?) != chunk.digest {
                return Err(Error::Changed);
            }
        }
    }
    Ok(())
}

fn upload(
    lib: &Library,
    transport: &mut impl Transport,
    envelope: &Envelope,
    merged: &mut Versions,
) -> Result<Vec<String>> {
    let mut objects = vec![];
    let mut uploaded = HashMap::<String, String>::new();
    for version in merged.values_mut() {
        for (name, file) in &mut version.audio {
            let Source::Local(source) = &file.source else {
                continue;
            };
            let sha = if let Some(sha) = uploaded.get(&file.digest) {
                sha.clone()
            } else {
                let bytes = lib.read_audio(source, name)?;
                if hash(&bytes) != file.digest {
                    return Err(Error::Changed);
                }
                let sha = transport.write_blob(&envelope.pack(&bytes, Kind::Audio)?)?;
                objects.push(sha.clone());
                uploaded.insert(file.digest.clone(), sha.clone());
                sha
            };
            file.source = Source::Remote(sha);
        }
    }
    Ok(objects)
}

fn manifest(merged: &Versions, archive: Vec<Value>, settings: Option<Value>) -> Result<Manifest> {
    let mut items = Vec::with_capacity(merged.len());
    for version in merged.values() {
        let mut audio = vec![];
        for (name, chunk) in &version.audio {
            let Source::Remote(sha) = &chunk.source else {
                return Err(Error::InvalidArchive);
            };
            audio.push(Audio(name.clone(), chunk.digest.clone(), sha.clone()));
        }
        items.push((version.item.clone(), audio));
    }
    Ok(Manifest {
        version: 1,
        items,
        object_archive: archive,
        settings,
    })
}

enum Change {
    Audio {
        id: String,
        name: String,
        path: TempPath,
    },
    Record {
        id: String,
        item: Value,
    },
}

fn stage_audio(lib: &Library, id: &str, name: &str, bytes: &[u8]) -> Result<Change> {
    let storage = &lib.storage;
    let filename = storage.media_name(id, name, false)?;
    let mut temp = NamedTempFile::new_in(persist_path(&storage.root)?)?;
    if let Some(key) = &storage.key {
        temp.write_all(&crate::crypto::seal(key, &filename, bytes)?)?;
    } else {
        temp.write_all(bytes)?;
    }
    temp.as_file().sync_all()?;
    Ok(Change::Audio {
        id: id.to_owned(),
        name: name.to_owned(),
        path: temp.into_temp_path(),
    })
}

fn pull(
    lib: &Library,
    transport: &mut impl Transport,
    envelope: &Envelope,
    local: &Versions,
    merged: &Versions,
    include_audio: bool,
) -> Result<(usize, VecDeque<Change>)> {
    let mut entries: Vec<_> = merged.iter().collect();
    // A conflicting edit may need the original audio, even when audio sync is
    // disabled. Commit every copy before replacing the local source.
    entries.sort_by_key(|(_, v)| v.item.get("syncConflictOf").is_none());
    let mut pulled = 0;
    let mut changes = VecDeque::new();
    for (id, version) in entries {
        // Preserve the remote version but never download into a live draft.
        if lib.get(id).is_some_and(|entry| entry.status == "recording") {
            continue;
        }
        let before = local.get(id);
        let mut changed = false;
        if version.item["deleted"] != true {
            if include_audio {
                for (name, chunk) in &version.audio {
                    if before
                        .and_then(|v| v.audio.get(name))
                        .is_some_and(|c| c.digest == chunk.digest)
                    {
                        continue;
                    }
                    let Source::Remote(sha) = &chunk.source else {
                        return Err(Error::InvalidArchive);
                    };
                    let bytes = envelope.unpack(&transport.read_blob(sha)?, Kind::Audio)?;
                    if bytes.len() > 6 * 1024 * 1024 || hash(&bytes) != chunk.digest {
                        return Err(Error::InvalidArchive);
                    }
                    changes.push_back(stage_audio(lib, id, name, &bytes)?);
                    changed = true;
                }
            } else if let Some(source) = &version.local_copy {
                let existing = lib.storage.recording_files(id)?;
                for name in lib
                    .storage
                    .recording_files(source)?
                    .into_iter()
                    .filter(|n| audio_name(n))
                {
                    if !existing.contains(&name) {
                        let bytes = lib.read_audio(source, &name)?;
                        changes.push_back(stage_audio(lib, id, &name, &bytes)?);
                        changed = true;
                    }
                }
            }
        }
        if before.is_none_or(|v| v.revision != version.revision) {
            changes.push_back(Change::Record {
                id: id.clone(),
                item: version.item.clone(),
            });
            changed = true;
        }
        if changed {
            pulled += 1
        }
    }
    Ok((pulled, changes))
}

fn read_state(storage: &mut Storage, name: &str) -> Result<Option<State>> {
    if file(&storage.path(name))?.is_none() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_value(storage.read_json(name)?)?))
}

/// Shares immutable entries with the live library. Only the foreground owner
/// can apply the result. A dropped or failed transfer removes its staged files.
pub struct SyncSnapshot(Library);
struct PendingPreferences {
    edits: u64,
    expected: Value,
    remote: Value,
    next: Value,
}

pub struct PendingSync {
    storage: Storage,
    content_revision: u64,
    changes: VecDeque<Change>,
    entry_edits: u64,
    // Reuse the background snapshot without cloning entry bodies. Records
    // omitted from it may finish transcription while a transfer is in flight.
    published: BTreeMap<String, Arc<Entry>>,
    base: Option<State>,
    state_key: String,
    state: State,
    settings: Option<PendingPreferences>,
    recovery: Option<Vec<u8>>,
    digests: AudioDigests,
    report: Report,
    started: bool,
    finished: bool,
}

impl SyncSnapshot {
    pub fn capture(lib: &Library) -> Result<Self> {
        Ok(Self(lib.snapshot()?))
    }
    pub fn transfer(
        self,
        transport: &mut impl Transport,
        options: Options<'_>,
    ) -> Result<PendingSync> {
        transfer(self, transport, options)
    }
}

impl PendingSync {
    /// Limit foreground work when several hundred files are received at once.
    /// Concurrent edits to published entries or media stop before the next file.
    pub fn advance(&mut self, lib: &mut Library) -> Result<Option<Report>> {
        if self.finished {
            return Err(Error::Changed);
        }
        self.finished = true;
        let result = self.apply_next(lib);
        self.finished = !matches!(result, Ok(None));
        result
    }

    fn apply_next(&mut self, lib: &mut Library) -> Result<Option<Report>> {
        lib.ensure_primary()?;
        if lib.content_revision() != self.content_revision
            || lib.root() != self.storage.root
            || lib.storage.key != self.storage.key
        {
            return Err(Error::Changed);
        }
        if self.entry_edits != lib.entry_edits {
            // Normal capture ticks and draft edits never scan the library.
            // A changed published entry must still invalidate the old pull.
            if self.published.iter().any(|(id, prior)| {
                lib.entries
                    .get(id)
                    .is_none_or(|now| !Arc::ptr_eq(prior, now))
            }) {
                return Err(Error::Changed);
            }
            self.entry_edits = lib.entry_edits;
        }
        self.storage.assert_current()?;
        lib.storage.assert_writable()?;
        if !self.started {
            if read_state(&mut lib.storage, &self.state_key)? != self.base {
                return Err(Error::Changed);
            }
            lib.digests = std::mem::take(&mut self.digests);
            self.started = true;
        }
        let start = std::time::Instant::now();
        while let Some(change) = self.changes.pop_front() {
            let (Change::Audio { id, .. } | Change::Record { id, .. }) = &change;
            if !self.published.contains_key(id) && lib.get(id).is_some() {
                return Err(Error::Changed);
            }
            match change {
                Change::Audio { id, name, path } => {
                    let filename = lib.storage.media_name(&id, &name, true)?;
                    let target = lib.storage.path(&filename);
                    file(&path)?.ok_or(Error::Changed)?;
                    file(&target)?;
                    path.persist(persist_path(&target)?).map_err(|e| e.error)?;
                    lib.digests.remove_recording(&id);
                    lib.revision += 1;
                }
                Change::Record { id, item } if item["deleted"] == true => {
                    lib.commit_deletion(&id, item)?;
                    self.published.remove(&id);
                }
                Change::Record { id, item } => {
                    lib.put(serde_json::from_value(item)?)?;
                    self.published.insert(id.clone(), lib.entries[&id].clone());
                }
            }
            self.entry_edits = lib.entry_edits;
            self.content_revision = lib.content_revision();
            if start.elapsed().as_millis() >= 6 {
                return Ok(None);
            }
        }
        if let Some(prefs) = self.settings.take()
            && let Some(next) = if prefs.edits == lib.preference_edits {
                Some(prefs.next)
            } else {
                // Preserve local typing and device fields. The saved baseline
                // still describes the remote state, so edits travel next time.
                apply(lib.settings(), &prefs.remote, &prefs.expected)?
            }
        {
            lib.storage.write_json("settings", &next)?;
            lib.settings = next;
            lib.revision += 1;
        }
        if let Some(bytes) = self.recovery.take() {
            atomic(&lib.root().join(".resona-recovery"), &bytes, true)?
        }
        lib.storage.write_json(&self.state_key, &self.state)?;
        Ok(Some(std::mem::take(&mut self.report)))
    }

    pub fn commit(mut self, lib: &mut Library) -> Result<Report> {
        loop {
            if let Some(report) = self.advance(lib)? {
                return Ok(report);
            }
        }
    }
}

/// Check the destination and decrypt its manifest without creating a branch,
/// uploading data or modifying local credentials. Returns true for an archive.
pub fn check_connection(transport: &mut impl Transport, options: Options<'_>) -> Result<bool> {
    if transport.verify_connection()?.is_empty() {
        return Err(Error::InvalidArchive);
    }
    let Some(sha) = transport.head(false)?.and_then(|head| head.manifest) else {
        if options.encrypted && options.passphrase.trim().is_empty() {
            return Err(Error::Authentication);
        }
        return Ok(false);
    };
    let raw = transport.read_blob(&sha)?;
    let envelope = Envelope::open(options.encrypted, options.passphrase, Some(&raw))?;
    Manifest::decode(&raw, &envelope)?;
    Ok(true)
}

pub fn synchronize(
    lib: &mut Library,
    transport: &mut impl Transport,
    options: Options<'_>,
) -> Result<Report> {
    SyncSnapshot::capture(lib)?
        .transfer(transport, options)?
        .commit(lib)
}

fn transfer(
    SyncSnapshot(mut lib): SyncSnapshot,
    transport: &mut impl Transport,
    options: Options<'_>,
) -> Result<PendingSync> {
    if options.encrypted && options.passphrase.trim().is_empty() {
        return Err(Error::Authentication);
    }
    let identity = transport.verify_connection()?;
    if identity.is_empty() {
        return Err(Error::InvalidArchive);
    }
    let state_key = format!("sync-{}", hash(identity.to_lowercase()));
    let previous = read_state(&mut lib.storage, &state_key)?;
    let default = State::default();
    let base = previous.as_ref().unwrap_or(&default);
    for _ in 0..5 {
        let local = local_versions(&mut lib, options.audio)?;
        let local_settings = portable_settings(lib.settings());
        let mut head = transport.head(options.mode == Mode::Normal && base.revisions.is_empty())?;
        if options.mode == Mode::New && head.is_none() {
            head = transport.head(true)?
        }
        let head = head.ok_or(Error::Changed)?;
        if (options.mode == Mode::New && head.manifest.is_some())
            || (options.mode == Mode::Existing && head.manifest.is_none())
        {
            return Err(Error::Changed);
        }
        let raw = head
            .manifest
            .as_deref()
            .map(|sha| transport.read_blob(sha))
            .transpose()?;
        let envelope = Envelope::open(options.encrypted, options.passphrase, raw.as_deref())?;
        let source = match raw {
            Some(data) => Manifest::decode(&data, &envelope)?,
            None => Manifest {
                version: 1,
                items: vec![],
                object_archive: vec![],
                settings: None,
            },
        };
        let remote_settings = source.settings.as_ref().map(sanitize_settings);
        let settings = merge_settings(
            &local_settings,
            remote_settings.as_ref(),
            base.settings.as_ref(),
            options.mode == Mode::Existing,
        );
        let remote = remote_versions(source.items)?;
        check_orphans(&lib, &remote, &local, options.audio)?;
        let (mut merged, archive) =
            merge(&local, &remote, &base.revisions, &source.object_archive)?;
        let pushed = merged
            .iter()
            .filter(|(id, v)| v.changed_from(remote.get(*id)))
            .count();
        if pushed > 0
            || archive != source.object_archive
            || settings != remote_settings
            || options.mode == Mode::New
        {
            let objects = upload(&lib, transport, &envelope, &mut merged)?;
            let bytes = manifest(&merged, archive, settings.clone())?.encode(&envelope)?;
            let sha = transport.write_blob(&bytes)?;
            if !transport.publish(&head, &sha, &objects)? {
                continue;
            }
        }
        let (pulled, changes) = pull(&lib, transport, &envelope, &local, &merged, options.audio)?;
        let next = settings
            .as_ref()
            .map(|v| apply(lib.settings(), v, &local_settings))
            .transpose()?
            .flatten();
        let mut revisions: BTreeMap<_, _> =
            merged.into_iter().map(|(id, v)| (id, v.revision)).collect();
        // An excluded entry has not observed the remote head. Retain its
        // previous ancestor so finalization cannot silently win a conflict.
        for (id, entry) in &lib.entries {
            if entry.status == "recording" {
                if let Some(before) = base.revisions.get(id) {
                    revisions.insert(id.clone(), before.clone());
                } else {
                    revisions.remove(id);
                }
            }
        }
        let state = State {
            extra: base.extra.clone(),
            revisions,
            settings: settings
                .as_ref()
                .and_then(Value::as_object)
                .map(|s| s.iter().map(|(k, v)| (k.clone(), revision(v))).collect()),
        };
        let recovery = if options.encrypted
            && let Some(key) = &lib.storage.key
        {
            let record = crate::storage::optional(&lib.root().join(".resona-recovery"), 32768)?;
            let same = record
                .as_deref()
                .and_then(|r| crate::crypto::shared_password(r, key).ok())
                .is_some_and(|s| s.as_str() == options.passphrase);
            if same
                || (record.is_none()
                    && crate::crypto::direct_key(options.passphrase).as_ref() == Some(key))
            {
                None
            } else {
                Some(crate::crypto::wrap_key(options.passphrase, key)?)
            }
        } else {
            None
        };
        lib.entries.retain(|_, entry| entry.status != "recording");
        return Ok(PendingSync {
            storage: lib.storage.reader(),
            content_revision: lib.content_revision(),
            changes,
            entry_edits: lib.entry_edits,
            published: lib.entries,
            base: previous,
            state_key,
            state,
            settings: next.zip(settings).map(|(next, remote)| PendingPreferences {
                edits: lib.preference_edits,
                expected: local_settings,
                remote,
                next,
            }),
            recovery,
            digests: lib.digests,
            report: Report { pushed, pulled },
            started: false,
            finished: false,
        });
    }
    Err(Error::Changed)
}
