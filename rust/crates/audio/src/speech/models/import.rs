//! Import only weights understood by this build, never code from an old profile.
use super::{CATALOG, ModelId, ModelSpec, ModelStore, Result, SpeechError, check, metadata};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::AtomicBool,
};

impl ModelStore {
    /// Copy all compatible Electron weights, including currently inactive
    /// models, VAD and diarization. Only the pinned catalog's exact filenames,
    /// lengths, GGUF magic and SHA-256 are accepted. CUDA, executables, markers,
    /// unknown files and directories are never imported.
    ///
    /// Safe to retry on an already migrated profile: existing destinations are
    /// never replaced, and every new weight is published atomically. The source
    /// remains read-only. Missing/invalid individual weights are skipped; I/O
    /// failures, unsafe directories and cancellation are returned to the caller.
    /// Run on a background worker; verifying a whole library may read gigabytes.
    pub fn import_verified_from(&self, source: &Path, cancel: &AtomicBool) -> Result<Vec<ModelId>> {
        self.import_catalog(source, cancel, &CATALOG)
    }

    fn import_catalog(
        &self,
        source: &Path,
        cancel: &AtomicBool,
        catalog: &[ModelSpec],
    ) -> Result<Vec<ModelId>> {
        check(cancel)?;
        let Some(source) = directory(source, false)? else {
            return Ok(vec![]);
        };
        // Never let an import write into its source, including nested stores.
        let target = std::path::absolute(&self.dir)?;
        if overlaps(&source, &target) {
            return Err(SpeechError::Path);
        }
        let destination = directory(&target, true)?.ok_or(SpeechError::Path)?;
        let destination_meta = metadata(&destination)?.ok_or(SpeechError::Path)?;
        let mut imported = vec![];
        for spec in catalog {
            check(cancel)?;
            // Only weights distributed by the legacy Electron catalog.
            if matches!(spec.id, ModelId::Tinyasr | ModelId::CohereNano) {
                continue;
            }
            if !matches!(
                Path::new(&spec.filename)
                    .components()
                    .collect::<Vec<_>>()
                    .as_slice(),
                [Component::Normal(_)]
            ) || !spec.filename.ends_with(".gguf")
            {
                return Err(SpeechError::Model);
            }
            let target = destination.join(&spec.filename);
            if exists(&target)? {
                continue;
            }
            let source_path = source.join(&spec.filename);
            let Some(before) = weight(&source_path, spec.bytes)? else {
                continue;
            };
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                // Open links themselves and prevent writes or replacement
                // while copying. A reparse point fails the metadata check.
                options.custom_flags(0x00200000).share_mode(1);
            }
            let mut input = options.open(&source_path)?;
            if !same(&before, &input.metadata()?)
                || !weight(&source_path, spec.bytes)?.is_some_and(|now| same(&before, &now))
            {
                continue;
            }
            verify_directory(&destination, &destination_meta)?;
            let mut stage = tempfile::Builder::new()
                .prefix(".resona-import-")
                .suffix(".partial")
                .tempfile_in(&destination)?;
            if !copy_verified(&mut input, stage.as_file_mut(), spec, cancel)? {
                continue;
            }
            // Validate the same opened source after the copy as well. A file
            // changed during the transfer must not become an installed model.
            if !weight(&source_path, spec.bytes)?.is_some_and(|now| same(&before, &now)) {
                continue;
            }
            verify_directory(&destination, &destination_meta)?;
            check(cancel)?;
            match stage.persist_noclobber(&target) {
                Ok(_) => imported.push(spec.id),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.error.into()),
            }
        }
        Ok(imported)
    }
}

fn copy_verified(
    input: &mut impl Read,
    output: &mut File,
    spec: &ModelSpec,
    cancel: &AtomicBool,
) -> Result<bool> {
    let mut magic = [0; 4];
    match input.read_exact(&mut magic) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(e) => return Err(e.into()),
    }
    if &magic != b"GGUF" {
        return Ok(false);
    }
    let mut buffer = vec![0; 1024 * 1024];
    let mut bytes = 4u64;
    let mut hash = Sha256::new();
    hash.update(magic);
    output.write_all(&magic)?;
    loop {
        check(cancel)?;
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > spec.bytes {
            return Ok(false);
        }
        hash.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    if bytes != spec.bytes || format!("{:x}", hash.finalize()) != spec.sha256 {
        return Ok(false);
    }
    output.sync_all()?;
    Ok(true)
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Do not follow links in either the profile or its models directory. Create
/// only missing directory components, using the same metadata check as stores.
fn directory(path: &Path, create: bool) -> Result<Option<PathBuf>> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(SpeechError::Path);
    }
    // Keep verbatim Windows drive and UNC prefixes intact. Rebuilding the
    // prefix one component at a time can produce an invalid intermediate path.
    for current in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match metadata(current)? {
            Some(meta) if meta.is_dir() => {}
            Some(_) => return Err(SpeechError::Path),
            None if create => {
                match fs::create_dir(current) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.into()),
                }
                if !metadata(current)?.is_some_and(|m| m.is_dir()) {
                    return Err(SpeechError::Path);
                }
            }
            None => return Ok(None),
        }
    }
    Ok(Some(path.to_owned()))
}

fn overlaps(source: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    let (source, target) = (
        PathBuf::from(source.to_string_lossy().to_lowercase()),
        PathBuf::from(target.to_string_lossy().to_lowercase()),
    );
    source.starts_with(&target) || target.starts_with(&source)
}

fn weight(path: &Path, bytes: u64) -> Result<Option<fs::Metadata>> {
    match metadata(path) {
        Ok(Some(meta)) if meta.is_file() && meta.len() == bytes => Ok(Some(meta)),
        Ok(_) | Err(SpeechError::Path) => Ok(None),
        Err(e) => Err(e),
    }
}

fn same(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return false;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if before.creation_time() != after.creation_time() || after.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    before.len() == after.len() && before.modified().ok() == after.modified().ok()
}

fn verify_directory(path: &Path, before: &fs::Metadata) -> Result<()> {
    let Some(checked) = directory(path, false)? else {
        return Err(SpeechError::Path);
    };
    let after = metadata(&checked)?.ok_or(SpeechError::Path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(SpeechError::Path);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if before.creation_time() != after.creation_time() {
            return Err(SpeechError::Path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
