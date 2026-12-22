use crate::updates::regular;
use resona_library::{Error, ImportSource, Result};
use std::path::{Path, PathBuf};

pub(crate) fn discover(
    electron: &Path,
    profile: &Path,
    current: &Path,
) -> Result<Option<ImportSource>> {
    if !regular(electron)?.is_some_and(|meta| meta.is_dir()) {
        return Ok(None);
    }
    // Electron writes a pointer for Documents and relocated libraries. If it
    // exists, only ImportSource may resolve it and check the matching marker.
    // Without a pointer, probe only the legacy vault in the Electron profile.
    if regular(&electron.join("library-location.json"))?.is_none()
        && !regular(&electron.join("vault"))?.is_some_and(|meta| meta.is_dir())
    {
        return Ok(None);
    }
    let source = ImportSource::from_folder(electron)?;
    if overlaps_destination(&source, profile, current)? {
        return Ok(None);
    }
    Ok(Some(source))
}

pub(super) fn selected(folder: &Path, profile: &Path, current: &Path) -> Result<ImportSource> {
    let source = ImportSource::from_folder(folder)?;
    if overlaps_destination(&source, profile, current)? {
        return Err(Error::Inconsistent);
    }
    Ok(source)
}

fn overlaps_destination(source: &ImportSource, profile: &Path, current: &Path) -> Result<bool> {
    for path in [profile, current] {
        let path = path.canonicalize()?;
        if source.root().starts_with(&path) || path.starts_with(source.root()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// An uninstaller may leave Documents/Resona but remove the Electron profile.
/// Only inspect this fallback after an explicit import request and only if
/// Electron did not specify a source. Never guess past a stale pointer.
pub(super) fn find_for_import(
    electron: &Path,
    profile: &Path,
    current: &Path,
    documents: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<ImportSource>> {
    let source = discover(electron, profile, current)?;
    if source.is_some()
        || regular(&electron.join("library-location.json"))?.is_some()
        || regular(&electron.join("vault"))?.is_some()
    {
        return Ok(source);
    }
    let Some(documents) = documents() else {
        return Ok(None);
    };
    let folder = documents.join("Resona");
    if !regular(&folder)?.is_some_and(|meta| meta.is_dir())
        || !regular(&folder.join(".resona-library"))?.is_some_and(|meta| meta.is_file())
        || !(regular(&folder.join("settings.json"))?.is_some()
            || regular(&folder.join("settings.box"))?.is_some())
    {
        return Ok(None);
    }
    let source = ImportSource::from_folder(&folder)?;
    Ok((!overlaps_destination(&source, profile, current)?).then_some(source))
}
