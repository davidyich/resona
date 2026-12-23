use crate::updates::regular;
use resona_library::{Error, ImportSource, Result};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) struct Upgrade {
    profile: PathBuf,
    pub use_device: bool,
    pub can_complete: bool,
}

/// Only an exact match to the installed Electron profile is a local upgrade.
/// Standalone folders keep the credential-free import path.
pub(super) fn upgrade(
    source: &ImportSource,
    electron: Option<PathBuf>,
    destination: &Path,
) -> Option<Upgrade> {
    let profile = electron?;
    if !regular(&profile).ok()??.is_dir() || !source.matches_profile(&profile).ok()? {
        return None;
    }
    Some(Upgrade {
        use_device: source.matches_device_profile(&profile).ok()?,
        can_complete: resona_library::Library::is_imported_copy(destination).unwrap_or(false),
        profile,
    })
}

pub(super) fn import_local(
    library: &mut resona_library::Library,
    profile: &Path,
    source: &ImportSource,
    upgrade: &Upgrade,
    defaults: Option<&serde_json::Value>,
    password: Option<&str>,
    complete: bool,
) -> Result<()> {
    let electron = &upgrade.profile;
    let source = &source.clone().for_upgrade(electron)?;
    if complete && !upgrade.can_complete {
        return Err(Error::Changed);
    }
    // Models are independent of the encrypted library. Publish only verified
    // weights in the new profile. A failed transfer never switches libraries.
    let models = resona_audio::speech::ModelStore::new(profile.join("models"));
    models
        .import_verified_from(
            &electron.join("models"),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .map_err(|_| Error::ModelImport)?;
    if complete {
        return library.complete_electron_import(profile, source);
    }
    if !upgrade.use_device {
        return library.import_at_setup(
            profile,
            source,
            password,
            defaults.unwrap_or_else(|| library.settings()),
        );
    }
    #[cfg(target_os = "macos")]
    {
        use resona_library::MacKeychain;
        let safe = MacKeychain::for_electron_import(electron, source)?;
        library.import_with_device_key(profile, source, defaults, &safe, |staged| {
            Ok(Box::new(MacKeychain::for_imported_copy(
                profile,
                staged,
                crate::profile::PRODUCT,
            )?))
        })
    }
    #[cfg(windows)]
    {
        use resona_library::WindowsKeychain;
        let safe = WindowsKeychain::for_electron_import(electron, source)?;
        library.import_with_device_key(profile, source, defaults, &safe, |_| {
            Ok(Box::new(WindowsKeychain::for_profile(profile)?))
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err(Error::Locked)
}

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
