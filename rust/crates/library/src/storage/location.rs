mod erase;
mod import;
#[cfg(test)]
mod tests;

use super::{atomic, directory, file, info, optional};
use crate::{Error, Library, Result, entry::uuid};
pub use import::ImportSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const MARKER: &str = ".resona-library";
const POINTER: &str = "library-location.json";

#[derive(Serialize, Deserialize)]
struct Location {
    path: PathBuf,
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<Box<Location>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    imported: Option<bool>,
}

impl Location {
    fn identify(path: &Path) -> Result<Self> {
        Ok(Self {
            path: std::path::absolute(path)?,
            id: read_marker(path)?,
            previous: None,
            imported: None,
        })
    }

    fn is_copy(&self, profile: &Path) -> bool {
        // Beta 5 named each verified copy with tempfile's six-character
        // suffix. Only recognize it directly inside this particular profile.
        self.imported
            .unwrap_or_else(|| self.in_import_folder(profile))
    }

    fn in_import_folder(&self, profile: &Path) -> bool {
        self.path.parent() == Some(profile)
            && self
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|name| name.strip_prefix("Imported library "))
                .is_some_and(|suffix| {
                    suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
                })
    }

    fn verify(&self) -> Result<()> {
        if !self.path.is_absolute() || read_marker(&self.path)? != self.id {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

fn saved_location(profile: &Path) -> Result<Option<Location>> {
    if !directory(profile, false)? {
        return Err(Error::Changed);
    }
    optional(&profile.join(POINTER), 65536)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(Error::from))
        .transpose()
}

pub fn read_marker(root: &Path) -> Result<String> {
    if !directory(root, false)? {
        return Err(Error::Changed);
    }
    let id = optional(&root.join(MARKER), 36)?.ok_or(Error::Changed)?;
    String::from_utf8(id)
        .ok()
        .filter(|s| uuid(s))
        .ok_or(Error::Changed)
}

fn empty(path: &Path) -> Result<bool> {
    Ok(fs::read_dir(path)?.next().transpose()?.is_none())
}

/// Resolve an explicitly supplied profile. Never inspect a user's system
/// folders automatically, or silently replace a missing removable library.
pub fn library_location(profile: &Path, documents: Option<&Path>) -> Result<PathBuf> {
    if let Some(loc) = saved_location(profile)? {
        loc.verify()?;
        return Ok(loc.path);
    }
    let legacy = profile.join("vault");
    let existing = directory(&legacy, false)?;
    let Some(documents) = documents else {
        return Ok(legacy);
    };
    if existing && !empty(&legacy)? {
        return Ok(legacy);
    }
    free_documents_folder(documents, true)
}

fn free_documents_folder(documents: &Path, allow_empty: bool) -> Result<PathBuf> {
    if !documents.is_absolute() || !directory(documents, false)? {
        return Err(Error::Changed);
    }
    for n in 1..=100 {
        let name = if n == 1 {
            "Resona".to_string()
        } else {
            format!("Resona ({n})")
        };
        let candidate = documents.join(name);
        match info(&candidate)? {
            None => return Ok(candidate),
            Some(meta) if allow_empty && meta.is_dir() && empty(&candidate)? => {
                return Ok(candidate);
            }
            _ => {}
        }
    }
    Err(Error::Inconsistent)
}

// Copy into a private sibling first. A crash or a full disk during transfer
// must not leave a partial library at the normal Documents path.
fn publish_documents(
    profile: &Path,
    stage: tempfile::TempDir,
    location: &Location,
    names: Vec<String>,
) -> Result<std::sync::Arc<super::lease::WriteLease>> {
    let path = &location.path;
    if info(path)?.is_some() || read_marker(stage.path())? != location.id {
        return Err(Error::ImportDestination);
    }
    let files = names
        .into_iter()
        .chain([MARKER.into()])
        .map(|name| ManagedFile::new(stage.path(), name))
        .collect::<Result<Vec<_>>>()?;
    // Windows refuses to replace an existing directory. Its writer handle
    // excludes renames, so claim the published directory again immediately.
    fs::rename(stage.path(), path).map_err(|_| Error::ImportDestination)?;
    let _ = stage.keep();
    let lease = std::sync::Arc::new(super::lease::WriteLease::claim(path)?);
    location.verify()?;
    for item in &files {
        item.verify(&verify_path(path, &item.name, false)?)?;
    }
    if let Err(error) = save_location(profile, location) {
        // Only roll back our own unchanged files. A user or sync client
        // may already have put something else in this visible directory.
        let mut dirs = BTreeSet::new();
        for item in &files {
            if let Ok(file) = verify_path(path, &item.name, false)
                && item.verify(&file).is_ok()
                && fs::remove_file(&file).is_ok()
            {
                dirs.extend(
                    file.ancestors()
                        .skip(1)
                        .take_while(|d| *d != path)
                        .map(Path::to_owned),
                );
            }
        }
        for dir in dirs.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        drop(lease);
        let _ = fs::remove_dir(path);
        return Err(error);
    }
    Ok(lease)
}

fn remember(profile: &Path, root: &Path) -> Result<()> {
    let mut loc = Location::identify(root)?;
    if let Some(current) = saved_location(profile)? {
        if current.id == loc.id {
            loc.imported = current
                .imported
                .or_else(|| current.is_copy(profile).then_some(true));
        }
        loc.previous = current.previous;
    }
    save_location(profile, &loc)
}

fn save_location(profile: &Path, loc: &Location) -> Result<()> {
    let bytes = serde_json::to_vec(loc)?;
    let pointer = profile.join(POINTER);
    if optional(&pointer, 65536)?.as_ref() != Some(&bytes) {
        // Keep this pointer readable by the same loader even after many imports.
        if bytes.len() > 65536 || serde_json::from_slice::<Location>(&bytes).is_err() {
            return Err(Error::Inconsistent);
        }
        atomic(&pointer, &bytes, true)?
    }
    Ok(())
}

pub fn library_destination(
    selected: &Path,
    root: &Path,
    profile: &Path,
    app_dir: &Path,
) -> Result<PathBuf> {
    if !selected.is_absolute() || !directory(selected, false)? {
        return Err(Error::Inconsistent);
    }
    let dest = if empty(selected)? {
        selected.to_owned()
    } else {
        selected.join("Resona")
    };
    if directory(&dest, false)? && !empty(&dest)? {
        return Err(Error::Inconsistent);
    }
    let path = if dest == selected {
        selected.canonicalize()?
    } else {
        selected.canonicalize()?.join("Resona")
    };
    let source = root.canonicalize()?;
    if source.starts_with(&path)
        || path.starts_with(source)
        || path.starts_with(profile.canonicalize()?)
        || path.starts_with(app_dir.canonicalize()?)
    {
        return Err(Error::Inconsistent);
    }
    Ok(dest)
}

fn verify_path(root: &Path, name: &str, create: bool) -> Result<PathBuf> {
    if !directory(root, false)?
        || name.contains(['\\', ':', '\0'])
        || name.split('/').any(|v| matches!(v, "" | "." | ".."))
    {
        return Err(Error::Inconsistent);
    }
    let mut path = root.to_path_buf();
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        if parts.peek().is_some() {
            match directory(&path, create) {
                Ok(true) => continue,
                Ok(false) => return Err(Error::Changed),
                // Another worker may be copying a sibling track.
                Err(Error::Io(e))
                    if create
                        && e.kind() == std::io::ErrorKind::AlreadyExists
                        && directory(&path, false)? =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(path)
}

struct ManagedFile {
    name: String,
    meta: fs::Metadata,
    #[cfg(windows)]
    identity: (u32, u32, u32),
}

impl ManagedFile {
    #[cfg(windows)]
    fn identity(path: &Path) -> Result<(u32, u32, u32)> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        let opened = fs::File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let info = super::lease::file_info(&opened)?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(Error::Changed);
        }
        Ok((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }

    fn new(root: &Path, name: String) -> Result<Self> {
        let path = verify_path(root, &name, false)?;
        let meta = file(&path)?.ok_or(Error::Changed)?;
        Ok(Self {
            name,
            meta,
            #[cfg(windows)]
            identity: Self::identity(&path)?,
        })
    }

    fn verify(&self, path: &Path) -> Result<()> {
        let now = file(path)?.ok_or(Error::Changed)?;
        if now.len() != self.meta.len() || now.modified()? != self.meta.modified()? {
            return Err(Error::Changed);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if now.ino() != self.meta.ino() || now.dev() != self.meta.dev() {
                return Err(Error::Changed);
            }
        }
        #[cfg(windows)]
        if Self::identity(path)? != self.identity {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

fn digest(root: &Path, name: &str) -> Result<[u8; 32]> {
    let path = verify_path(root, name, false)?;
    let before = file(&path)?.ok_or(Error::Changed)?;
    let hash = copy_digest(&mut fs::File::open(&path)?, &mut std::io::sink())?;
    let after = file(&path)?.ok_or(Error::Changed)?;
    if before.len() != after.len() || before.modified()? != after.modified()? {
        return Err(Error::Changed);
    }
    Ok(hash)
}

fn copy_digest(input: &mut fs::File, output: &mut impl Write) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut bytes = [0u8; 64 * 1024];
    loop {
        let count = input.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        hash.update(&bytes[..count]);
        output.write_all(&bytes[..count])?;
    }
    Ok(hash.finalize().into())
}

struct Transfer {
    source: ManagedFile,
    copied: Option<(ManagedFile, [u8; 32])>,
}

// Cleanup can run after either an aborted transfer or a committed move. Check
// identity as well as contents before removing a path that may now be foreign.
fn cleanup(root: &Path, moves: &[Transfer], source: bool) -> bool {
    let cleaned = moves
        .par_iter()
        .map(|plan| {
            let Some((copy, expected)) = &plan.copied else {
                return true;
            };
            let item = if source { &plan.source } else { copy };
            let path = root.join(&item.name);
            digest(root, &item.name).ok().as_ref() == Some(expected)
                && item.verify(&path).is_ok()
                && fs::remove_file(path).is_ok()
        })
        .reduce(|| true, |a, b| a && b);
    // Include a directory whose first media file failed part-way through.
    let mut dirs = BTreeSet::new();
    for plan in moves {
        let Ok(path) = verify_path(root, &plan.source.name, false) else {
            continue;
        };
        for dir in path.ancestors().skip(1).take_while(|d| *d != root) {
            dirs.insert(dir.to_path_buf());
        }
    }
    for dir in dirs.into_iter().rev() {
        let _ = fs::remove_dir(dir);
    }
    cleaned
}

impl Library {
    pub fn remember_location(&mut self, profile: &Path) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        if self.storage.marker.is_none() {
            let id = Uuid::new_v4().to_string().into_bytes();
            atomic(&self.root().join(MARKER), &id, false)?;
            self.storage.marker = Some(id);
        }
        remember(profile, self.root())
    }

    /// The pointer changes only after the new copy is verified. A false result
    /// means an original file could not be removed after the successful move.
    pub fn relocate(&mut self, profile: &Path, selected: &Path, app_dir: &Path) -> Result<bool> {
        self.relocate_using(profile, selected, app_dir, 4, copy_digest)
    }

    fn relocate_using(
        &mut self,
        profile: &Path,
        selected: &Path,
        app_dir: &Path,
        workers: usize,
        transfer: impl Fn(&mut fs::File, &mut fs::File) -> Result<[u8; 32]> + Sync,
    ) -> Result<bool> {
        let target = library_destination(selected, self.root(), profile, app_dir)?;
        self.transfer_to(profile, target, false, workers, transfer, |_, _| {})
    }

    /// Called only after the installed Windows writer has authenticated the
    /// active library. Imported is also true after a *manual* move, so require
    /// the exact historical generated directory within this profile too.
    pub fn upgrade_profile_import(
        &mut self,
        profile: &Path,
        documents: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<()> {
        self.upgrade_profile_import_with_progress(profile, documents, |_, _| {})
    }

    /// Report verified files only. The original remains authoritative until
    /// the complete copy has been published and its location committed.
    pub fn upgrade_profile_import_with_progress(
        &mut self,
        profile: &Path,
        documents: impl FnOnce() -> Option<PathBuf>,
        progress: impl Fn(usize, usize) + Sync,
    ) -> Result<()> {
        let Some(location) = saved_location(profile)? else {
            return Ok(());
        };
        if !location.in_import_folder(profile) || !location.is_copy(profile) {
            return Ok(());
        }
        location.verify()?;
        if self.storage.lease.is_none() || location.path != self.root() {
            return Err(Error::Changed);
        }
        let docs = documents().ok_or(Error::Inconsistent)?;
        let target = free_documents_folder(&docs, false)?;
        if docs.canonicalize()?.starts_with(profile.canonicalize()?) {
            return Err(Error::Inconsistent);
        }
        // Keep the original as an untouched recovery copy. Reuse relocation's
        // hash checks, lease handoff, pointer commit and partial-file rollback.
        self.transfer_to(profile, target, true, 2, copy_digest, progress)?;
        Ok(())
    }

    fn transfer_to(
        &mut self,
        profile: &Path,
        target: PathBuf,
        preserve_source: bool,
        workers: usize,
        transfer: impl Fn(&mut fs::File, &mut fs::File) -> Result<[u8; 32]> + Sync,
        progress: impl Fn(usize, usize) + Sync,
    ) -> Result<bool> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        let root = self.root().to_path_buf();
        if library_location(profile, None)?.canonicalize()? != root.canonicalize()? {
            return Err(Error::Changed);
        }
        let published = target;
        let stage = if preserve_source {
            Some(
                tempfile::Builder::new()
                    .prefix(".resona-upgrade-")
                    .tempdir_in(published.parent().ok_or(Error::Inconsistent)?)?,
            )
        } else {
            None
        };
        let target = stage
            .as_ref()
            .map_or_else(|| published.clone(), |dir| dir.path().to_owned());
        let names = self.managed_files()?;
        let mut inventory = names
            .iter()
            .cloned()
            .chain(std::iter::once(MARKER.into()))
            .map(|name| {
                Ok(Transfer {
                    source: ManagedFile::new(&root, name)?,
                    copied: None,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers.min(inventory.len()))
            .build()
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let created = !directory(&target, false)?;
        directory(&target, true)?;
        let destination_lease = self
            .storage
            .lease
            .as_ref()
            .map(|_| super::lease::WriteLease::acquire(&target))
            .transpose()?;
        if !empty(&target)? {
            return Err(Error::Changed);
        }
        // Only a bounded number of open files and buffers are needed for a
        // long meeting. The pool joins all workers on error before rollback.
        let total = inventory.len();
        let verified = std::sync::Mutex::new(0);
        progress(0, total);
        let mut copy = || -> Result<()> {
            pool.install(|| {
                inventory.par_iter_mut().try_for_each(|plan| -> Result<()> {
                    let item = &plan.source;
                    let name = &item.name;
                    let source = verify_path(&root, name, false)?;
                    item.verify(&source)?;
                    let dest = verify_path(&target, name, true)?;
                    let dest = super::persist_path(&dest)?;
                    let folder = dest.parent().ok_or(Error::Inconsistent)?;
                    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
                    let expected = transfer(&mut fs::File::open(&source)?, temp.as_file_mut())?;
                    temp.as_file().sync_all()?;
                    item.verify(&source)?;
                    temp.persist_noclobber(&dest).map_err(|e| e.error)?;
                    plan.copied = Some((ManagedFile::new(&target, name.clone())?, expected));
                    if digest(&target, name)? != expected {
                        return Err(Error::Changed);
                    }
                    let mut count = verified.lock().unwrap();
                    *count += 1;
                    progress(*count, total);
                    Ok(())
                })
            })?;
            self.storage.assert_current()?;
            if library_location(profile, None)?.canonicalize()? != root.canonicalize()?
                || read_marker(&root)? != read_marker(&target)?
                || self.managed_files()? != names
            {
                return Err(Error::Changed);
            }
            for plan in &inventory {
                let original = &plan.source;
                let (dest, _) = plan.copied.as_ref().ok_or(Error::Changed)?;
                original.verify(&verify_path(&root, &original.name, false)?)?;
                dest.verify(&verify_path(&target, &dest.name, false)?)?;
            }
            if !preserve_source {
                remember(profile, &target)?;
            }
            Ok(())
        };
        if let Err(error) = copy() {
            pool.install(|| cleanup(&target, &inventory, false));
            drop(destination_lease);
            if created {
                let _ = fs::remove_dir(target);
            }
            return Err(error);
        }
        let destination_lease = if let Some(stage) = stage {
            let mut location = saved_location(profile)?.ok_or(Error::Changed)?;
            location.verify()?;
            if location.path != root || location.id != read_marker(&target)? {
                return Err(Error::Changed);
            }
            location.path = published.clone();
            location.imported = Some(true);
            drop(destination_lease);
            Some(publish_documents(profile, stage, &location, names)?)
        } else {
            destination_lease
        };
        self.storage.root = published;
        self.revision += 1;
        self.digests.clear();
        let cleaned = preserve_source || pool.install(|| cleanup(&root, &inventory, true));
        self.storage.lease = destination_lease;
        Ok(cleaned)
    }
}
