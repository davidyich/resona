use crate::{
    Error, Library, Result, crypto,
    entry::{audio_name, uuid},
    storage::{Storage, atomic, directory, file, optional, persist_path},
    topic::{MAX_FILE, MAX_PREVIEW},
};
use indexmap::IndexMap;
use serde_json::json;
use std::{fs, path::Path, sync::Arc, time::SystemTime};
use uuid::Uuid;

const MAX_CACHED_DIGESTS: usize = 2048;

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

fn stamp(path: &Path) -> Result<Stamp> {
    let m = file(path)?.ok_or(Error::NotFound)?;
    Ok(Stamp {
        size: m.len(),
        modified: m.modified()?,
        created: m.created().ok(),
    })
}

/// Keep only checksums in memory between syncs. Never cache plaintext or
/// ciphertext. Uploads still verify the bytes read at the time of upload.
#[derive(Clone, Default)]
pub(crate) struct AudioDigests(IndexMap<String, (Stamp, String)>);
impl AudioDigests {
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn remove_recording(&mut self, id: &str) {
        let prefix = format!("{id}/");
        self.0.retain(|k, _| !k.starts_with(&prefix));
    }

    // Called with names validated by recording_files, after asserting ownership
    // of the current vault. Compare metadata again after a cache miss.
    pub fn digest(&mut self, storage: &Storage, id: &str, name: &str) -> Result<String> {
        let key = format!("{id}/{name}");
        let path = storage.path(&key);
        let before = stamp(&path)?;
        if let Some((existing, digest)) = self.0.get(&key)
            && existing == &before
        {
            return Ok(digest.clone());
        }
        let digest = crypto::hash(
            storage
                .media(id, name, 6 * 1024 * 1024)?
                .ok_or(Error::NotFound)?,
        );
        if before != stamp(&path)? {
            return Err(Error::Changed);
        }
        self.0.shift_remove(&key);
        self.0.insert(key, (before, digest.clone()));
        if self.0.len() > MAX_CACHED_DIGESTS {
            self.0.shift_remove_index(0);
        }
        Ok(digest)
    }
}

/// Read-only access to the track list of one recording. Workers share the
/// snapshot and check the library marker and key before each media read.
#[derive(Clone)]
pub struct AudioSource(Arc<AudioSnapshot>);

struct AudioSnapshot {
    storage: Storage,
    id: String,
    tracks: Vec<crate::Track>,
    names: std::collections::HashSet<String>,
}

impl AudioSource {
    pub fn id(&self) -> &str {
        &self.0.id
    }
    pub fn tracks(&self) -> &[crate::Track] {
        &self.0.tracks
    }
    pub fn read_audio(&self, name: &str) -> Result<Vec<u8>> {
        if !self.0.names.contains(name) {
            return Err(Error::NotFound);
        }
        self.0
            .storage
            .media(self.id(), name, 6 * 1024 * 1024)?
            .ok_or(Error::NotFound)
    }
}

pub struct MarkdownAttachment {
    pub text: String,
    pub revision: i64,
    pub editable: bool,
}

/// Read capability for one published file. The storage reader verifies the
/// active key and library marker before decrypting either file on a worker.
#[derive(Clone)]
pub struct AttachmentSource(Arc<AttachmentSnapshot>);

/// A replacement prepared on a worker. Kept in a temporary file until the
/// owner revalidates the recording and publishes the new immutable file id.
pub struct PendingMarkdown {
    source: AttachmentSource,
    temp: tempfile::NamedTempFile,
    id: String,
    size: usize,
}

/// A worker may stage new files for a single recording. Publishing their
/// metadata and rolling back incomplete batches stay with the foreground owner.
pub struct AttachmentWriter {
    storage: Storage,
    recording: String,
}

impl AttachmentWriter {
    pub fn write(&self, file_id: &str, data: &[u8], preview: Option<&[u8]>) -> Result<()> {
        self.storage.assert_writable()?;
        let current = self.storage.reader().read_json(&self.recording)?;
        if current["id"] != self.recording
            || current["status"] != "recording"
            || current["kind"] == "dictation"
            || current.get("originalVersion").is_some()
            || current["deleted"] == true
        {
            return Err(Error::Changed);
        }
        self.storage
            .stage_attachment(&self.recording, file_id, data, preview)
    }
}
struct AttachmentSnapshot {
    storage: Storage,
    recording: String,
    id: String,
    name: String,
    size: u64,
    revision: i64,
    editable: bool,
}

impl AttachmentSource {
    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn read(&self, preview: bool) -> Result<Option<Vec<u8>>> {
        let file = &self.0;
        let data = file.storage.media(
            &file.recording,
            &attachment(&file.id, preview)?,
            if preview { MAX_PREVIEW } else { file.size },
        )?;
        if !preview && data.as_ref().is_some_and(|d| d.len() as u64 != file.size) {
            return Err(Error::Inconsistent);
        }
        Ok(data)
    }

    pub fn read_markdown(&self) -> Result<MarkdownAttachment> {
        let name = self.name().to_ascii_lowercase();
        if !(name.ends_with(".md") || name.ends_with(".markdown")) {
            return Err(Error::InvalidEntry);
        }
        let bytes = self.read(false)?.ok_or(Error::NotFound)?;
        Ok(MarkdownAttachment {
            text: String::from_utf8(bytes).map_err(|_| Error::InvalidEntry)?,
            revision: self.0.revision,
            editable: self.0.editable,
        })
    }

    pub fn stage_markdown(&self, revision: i64, text: &str) -> Result<PendingMarkdown> {
        use std::io::Write;
        if !self.0.editable || self.0.revision != revision {
            return Err(Error::Changed);
        }
        let original = self.read_markdown()?;
        let bom = if original.text.starts_with('\u{feff}') {
            "\u{feff}"
        } else {
            ""
        };
        let crlf =
            original.text.contains("\r\n") && !original.text.replace("\r\n", "").contains('\n');
        let data = if crlf {
            format!("{bom}{}", text.replace("\r\n", "\n").replace('\n', "\r\n"))
        } else {
            format!("{bom}{text}")
        };
        let size = data.len();
        if size as u64 > MAX_FILE {
            return Err(Error::InvalidEntry);
        }
        let id = Uuid::new_v4().to_string();
        let storage = &self.0.storage;
        let path = storage.media_name(&self.0.recording, &attachment(&id, false)?, false)?;
        let destination = storage.path(&path);
        let destination = persist_path(&destination)?;
        let mut temp =
            tempfile::NamedTempFile::new_in(destination.parent().ok_or(Error::Inconsistent)?)?;
        match &storage.key {
            Some(key) => temp.write_all(&crypto::seal(key, &path, data.as_bytes())?)?,
            None => temp.write_all(data.as_bytes())?,
        }
        temp.as_file().sync_all()?;
        Ok(PendingMarkdown {
            source: self.clone(),
            temp,
            id,
            size,
        })
    }
}

pub(crate) fn attachment_name(name: &str) -> bool {
    name.strip_prefix("attachment-")
        .and_then(|s| s.strip_suffix(".bin").or_else(|| s.strip_suffix(".thumb")))
        .is_some_and(uuid)
}

fn attachment(file_id: &str, preview: bool) -> Result<String> {
    if !uuid(file_id) {
        return Err(Error::InvalidEntry);
    }
    Ok(format!(
        "attachment-{file_id}.{}",
        if preview { "thumb" } else { "bin" }
    ))
}

pub(crate) fn managed_transcript(path: &Path, id: &str) -> Result<bool> {
    use std::io::Read;
    if file(path)?.is_none() {
        return Ok(false);
    }
    let header = format!("Resona transcript v1: {id}\n");
    let mut buffer = vec![0; header.len()];
    let mut f = fs::File::open(path)?;
    Ok(f.read_exact(&mut buffer).is_ok() && buffer == header.as_bytes())
}

impl Storage {
    pub(crate) fn media_name(&self, id: &str, name: &str, write: bool) -> Result<String> {
        if !uuid(id) || !(audio_name(name) || attachment_name(name)) {
            return Err(Error::InvalidEntry);
        }
        if write {
            self.assert_writable()?
        } else {
            self.assert_current()?
        }
        directory(&self.root.join(id), write)?;
        Ok(format!("{id}/{name}"))
    }

    fn media(&self, id: &str, name: &str, max: u64) -> Result<Option<Vec<u8>>> {
        let path = self.media_name(id, name, false)?;
        let bytes = optional(
            &self.path(&path),
            max + if self.encrypted() { 28 } else { 0 },
        )?;
        bytes.map(|b| self.decode(&path, b)).transpose()
    }

    fn write_media(&self, id: &str, name: &str, data: &[u8], replace: bool) -> Result<()> {
        let name = self.media_name(id, name, true)?;
        let path = self.path(&name);
        match &self.key {
            Some(key) => atomic(&path, &crypto::seal(key, &name, data)?, replace),
            None => atomic(&path, data, replace),
        }
    }

    fn stage_attachment(
        &self,
        id: &str,
        file_id: &str,
        data: &[u8],
        preview: Option<&[u8]>,
    ) -> Result<()> {
        if data.len() as u64 > MAX_FILE || preview.is_some_and(|b| b.len() as u64 > MAX_PREVIEW) {
            return Err(Error::InvalidEntry);
        }
        let name = attachment(file_id, false)?;
        self.write_media(id, &name, data, false)?;
        if let Some(preview) = preview
            && let Err(error) = self.write_media(id, &attachment(file_id, true)?, preview, false)
        {
            self.assert_writable()?;
            fs::remove_file(self.path(&format!("{id}/{name}")))?;
            return Err(error);
        }
        Ok(())
    }

    pub fn remove_attachment(&self, id: &str, file_id: &str) -> Result<()> {
        self.assert_writable()?;
        for preview in [true, false] {
            let name = self.media_name(id, &attachment(file_id, preview)?, false)?;
            let path = self.path(&name);
            if file(&path)?.is_some() {
                fs::remove_file(path)?
            }
        }
        Ok(())
    }

    pub fn recording_files(&self, id: &str) -> Result<Vec<String>> {
        if !uuid(id) {
            return Err(Error::InvalidEntry);
        }
        let dir = self.root.join(id);
        if !directory(&dir, false)? {
            return Ok(vec![]);
        }
        let mut files = vec![];
        for item in fs::read_dir(dir)? {
            let item = item?;
            let Ok(filename) = item.file_name().into_string() else {
                continue;
            };
            let name = filename.strip_suffix(".box").unwrap_or(&filename);
            if audio_name(name) || attachment_name(name) {
                if filename.ends_with(".box") != self.encrypted() || file(&item.path())?.is_none() {
                    return Err(Error::Inconsistent);
                }
            } else if self.encrypted()
                || filename != "transcript.txt"
                || !item.file_type()?.is_file()
                || !managed_transcript(&item.path(), id)?
            {
                continue;
            }
            files.push(name.into());
        }
        files.sort();
        Ok(files)
    }

    pub fn remove_recording(&self, id: &str) -> Result<()> {
        self.assert_writable()?;
        for name in self.recording_files(id)? {
            fs::remove_file(self.path(&format!("{id}/{name}")))?;
        }
        match fs::remove_dir(self.root.join(id)) {
            Err(e)
                if !matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Err(e.into())
            }
            _ => Ok(()),
        }
    }
}

impl Library {
    pub fn audio_source(&self, id: &str) -> Result<AudioSource> {
        let entry = self.get(id).ok_or(Error::NotFound)?;
        Ok(AudioSource(Arc::new(AudioSnapshot {
            storage: self.media_storage(id).reader(),
            id: id.into(),
            tracks: entry.tracks.clone(),
            names: entry.tracks.iter().map(|t| t.name.clone()).collect(),
        })))
    }
    pub fn read_audio(&self, id: &str, name: &str) -> Result<Vec<u8>> {
        if !audio_name(name) {
            return Err(Error::InvalidEntry);
        }
        self.media_storage(id)
            .media(id, name, 6 * 1024 * 1024)?
            .ok_or(Error::NotFound)
    }
    pub fn write_audio(&mut self, id: &str, name: &str, data: &[u8]) -> Result<()> {
        if self.original_version(id).is_some() {
            return Err(Error::ReadOnly);
        }
        if !audio_name(name) || data.len() > 6 * 1024 * 1024 {
            return Err(Error::InvalidEntry);
        }
        self.storage.write_media(id, name, data, true)?;
        self.digests.0.shift_remove(&format!("{id}/{name}"));
        if self
            .get(id)
            .is_some_and(|entry| entry.status == "recording")
        {
            self.draft_edits += 1;
        }
        self.revision += 1;
        Ok(())
    }

    pub fn available(&self, id: &str) -> bool {
        let media = self.media_storage(id);
        self.get(id).is_some_and(|e| {
            !e.tracks.is_empty()
                && media.assert_current().is_ok()
                && directory(&media.root.join(id), false).is_ok_and(|v| v)
                && e.tracks.iter().all(|t| {
                    file(&media.path(&format!("{id}/{}", t.name))).is_ok_and(|f| f.is_some())
                })
        })
    }

    pub fn attachment_writer(&self, id: &str) -> Result<AttachmentWriter> {
        self.storage.assert_writable()?;
        if self.original_version(id).is_some() {
            return Err(Error::ReadOnly);
        }
        let entry = self.get(id).ok_or(Error::NotFound)?;
        if entry.status != "recording"
            || entry.kind == "dictation"
            || entry.extra.contains_key("originalVersion")
        {
            return Err(Error::Changed);
        }
        let mut storage = self.storage.reader();
        storage.writable = true;
        storage.lease = self.storage.lease.clone();
        Ok(AttachmentWriter {
            storage,
            recording: id.into(),
        })
    }

    pub fn add_attachment(
        &self,
        id: &str,
        file_id: &str,
        data: &[u8],
        preview: Option<&[u8]>,
    ) -> Result<()> {
        if self.original_version(id).is_some() {
            return Err(Error::ReadOnly);
        }
        if self
            .get(id)
            .is_none_or(|e| e.status != "recording" || e.kind == "dictation")
        {
            return Err(Error::InvalidEntry);
        }
        self.storage.stage_attachment(id, file_id, data, preview)
    }

    /// Roll back an attachment staged for a recording before its metadata
    /// became visible. Published files are removed by the normal edit path.
    pub fn remove_attachment(&self, id: &str, file_id: &str) -> Result<()> {
        if self.original_version(id).is_some() {
            return Err(Error::ReadOnly);
        }
        let entry = self.get(id).ok_or(Error::NotFound)?;
        if entry.status != "recording" || entry.objects.iter().any(|o| o["file"]["id"] == file_id) {
            return Err(Error::Changed);
        }
        self.storage.remove_attachment(id, file_id)
    }

    pub fn attachment_source(&self, id: &str, file_id: &str) -> Result<AttachmentSource> {
        let entry = self.get(id).ok_or(Error::NotFound)?;
        let object = entry
            .objects
            .iter()
            .find(|o| o["file"]["id"] == file_id)
            .ok_or(Error::NotFound)?;
        let size = object["file"]["size"]
            .as_u64()
            .filter(|n| *n <= MAX_FILE)
            .ok_or(Error::InvalidEntry)?;
        Ok(AttachmentSource(Arc::new(AttachmentSnapshot {
            storage: self.media_storage(id).reader(),
            recording: id.into(),
            id: file_id.into(),
            name: object["file"]["name"]
                .as_str()
                .ok_or(Error::InvalidEntry)?
                .into(),
            size,
            revision: entry.updated_at,
            editable: self.is_writable()
                && !matches!(entry.status.as_str(), "recording" | "processing")
                && self.original_version(id).is_none()
                && !entry.extra.contains_key("originalVersion"),
        })))
    }

    pub fn attachment(&self, id: &str, file_id: &str, preview: bool) -> Result<Option<Vec<u8>>> {
        match self.attachment_source(id, file_id) {
            Ok(source) => source.read(preview),
            Err(Error::NotFound) if self.get(id).is_some() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn read_markdown_attachment(&self, id: &str, file_id: &str) -> Result<MarkdownAttachment> {
        self.attachment_source(id, file_id)?.read_markdown()
    }

    pub fn save_markdown_attachment(
        &mut self,
        id: &str,
        file_id: &str,
        revision: i64,
        text: &str,
    ) -> Result<()> {
        let pending = self
            .attachment_source(id, file_id)?
            .stage_markdown(revision, text)?;
        self.commit_markdown(pending)
    }

    pub fn commit_markdown(&mut self, pending: PendingMarkdown) -> Result<()> {
        let PendingMarkdown {
            source,
            temp,
            id: next,
            size,
        } = pending;
        let id = &source.0.recording;
        let file_id = &source.0.id;
        source.0.storage.assert_current()?;
        let current = self.attachment_source(id, file_id)?;
        if current.0.storage.root != source.0.storage.root
            || !current.0.editable
            || current.0.revision != source.0.revision
        {
            return Err(Error::Changed);
        }
        let mut objects = self.get(id).ok_or(Error::NotFound)?.objects.clone();
        for object in &mut objects {
            if object["file"]["id"] == file_id.as_str() {
                object["file"]["id"] = next.clone().into();
                object["file"]["size"] = size.into();
            }
        }
        let path = self
            .storage
            .media_name(id, &attachment(&next, false)?, true)?;
        temp.persist_noclobber(persist_path(&self.storage.path(&path))?)
            .map_err(|e| e.error)?;
        if let Err(error) = self.update(id, json!({"objects":objects}))
            && !self
                .get(id)
                .is_some_and(|e| e.objects.iter().any(|o| o["file"]["id"] == next))
        {
            self.storage.remove_attachment(id, &next)?;
            return Err(error);
        }
        Ok(())
    }
}
