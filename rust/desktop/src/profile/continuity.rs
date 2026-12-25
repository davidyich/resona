//! A Stable upgrade can keep using the exact Electron profile.
//! Its pointer, Local State, models and device credentials stay together.
//! The selector never contains a path supplied by another program.
use super::*;
use crate::updates::regular;

const ADOPTED: &str = "electron-active";
const RESET: &[u8] = b"native-after-reset";

// Removing the selector would run first-time discovery again. The old
// vault may still contain unrelated files, or a previous library copy.
#[cfg(all(feature = "installed", not(feature = "test-channel")))]
#[derive(Clone, Debug)]
pub(crate) struct ResetRoute(PathBuf);

#[cfg(all(feature = "installed", not(feature = "test-channel")))]
impl ResetRoute {
    pub(crate) fn for_profile(profile: &Profile) -> Result<Option<Self>> {
        let Some((native, _)) = &profile._claim.route else {
            return Ok(None);
        };
        let route = Self(native.join(ADOPTED));
        route.verify()?;
        Ok(Some(route))
    }

    fn verify(&self) -> Result<()> {
        anyhow::ensure!(
            regular(&self.0)?.is_some_and(|m| m.is_file()) && fs::read(&self.0)? == b"Resona",
            "Profile selector changed"
        );
        Ok(())
    }

    pub(crate) fn stage(&self) -> Result<tempfile::NamedTempFile> {
        use std::io::Write;
        self.verify()?;
        let mut file = tempfile::NamedTempFile::new_in(self.0.parent().unwrap())?;
        file.write_all(RESET)?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    pub(crate) fn commit(&self, file: tempfile::NamedTempFile) -> Result<()> {
        self.verify()?;
        file.persist(&self.0)?;
        Ok(())
    }
}

// An adopted profile owns its recovery history even while its active
// drive is offline. Claim it before resolving the active library so the
// unlock window can offer a verified previous copy. Opening still checks
// the full selection under both leases.
pub(super) fn route(native: &Path, electron: &Path) -> Result<bool> {
    if regular(&native.join(ADOPTED))?.is_some() {
        let state = fs::read(native.join(ADOPTED))?;
        if state == RESET {
            return Ok(false);
        }
        anyhow::ensure!(state == b"Resona");
        anyhow::ensure!(regular(electron)?.is_some_and(|m| m.is_dir()));
        anyhow::ensure!(regular(&electron.join("library-location.json"))?.is_some());
        return Ok(true);
    }
    select(native, electron)
}

pub(super) fn select(native: &Path, electron: &Path) -> Result<bool> {
    let adopted = regular(&native.join(ADOPTED))?.is_some();
    if adopted {
        anyhow::ensure!(
            fs::read(native.join(ADOPTED))? == b"Resona",
            "Invalid profile selector"
        );
    }
    let vault = native.join("vault");
    if regular(&native.join("library-location.json"))?.is_some()
        || regular(&native.join("installation.json"))?.is_some()
        || (regular(&vault)?.is_some() && fs::read_dir(vault)?.next().transpose()?.is_some())
    {
        anyhow::ensure!(!adopted, "Both Resona profiles have changed");
        return Ok(false);
    }
    if regular(electron)?.is_none() {
        anyhow::ensure!(!adopted, "Previous Resona profile is unavailable");
        return Ok(false);
    }
    let pointer = regular(&electron.join("library-location.json"))?.is_some();
    if !pointer && regular(&electron.join("vault"))?.is_none() {
        anyhow::ensure!(
            !adopted && regular(&electron.join("installation.json"))?.is_none(),
            "Previous Resona library is unavailable"
        );
        return Ok(false);
    }
    // Never guess a Documents folder, repair a stale pointer, or open a
    // replacement vault after an adopted profile loses its pointer.
    anyhow::ensure!(!adopted || pointer, "Previous library location is missing");
    let source = resona_library::ImportSource::from_folder(electron)?;
    let root = source.root();
    anyhow::ensure!(
        !root.starts_with(native.canonicalize()?)
            && !native.canonicalize()?.starts_with(root)
            && !electron.canonicalize()?.starts_with(root),
        "Overlapping profile and library"
    );
    anyhow::ensure!(
        source.protected() || regular(&root.join("settings.json"))?.is_some(),
        "Previous library is incomplete"
    );
    anyhow::ensure!(
        source.matches_profile(electron)?,
        "Previous library changed"
    );
    Ok(true)
}

pub(super) fn remember(native: &Path) -> Result<()> {
    use std::io::Write;
    let selector = native.join(ADOPTED);
    if regular(&selector)?.is_none() {
        let mut file = tempfile::NamedTempFile::new_in(native)?;
        file.write_all(b"Resona")?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&selector)?;
    }
    anyhow::ensure!(fs::read(selector)? == b"Resona");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resona_library::{Entry, library_location, read_marker};

    #[test]
    fn exact_library_survives_retry_restart_and_occupied_documents() -> Result<()> {
        for custom in [false, true] {
            let tmp = tempfile::tempdir()?;
            let native = tmp.path().join("Resona GPUI/Resona");
            let old = tmp.path().join("Resona");
            let docs = tmp.path().join("Redirected Documents");
            for dir in [&native, &old, &docs.join("Resona")] {
                fs::create_dir_all(dir)?;
            }
            fs::write(docs.join("Resona/foreign"), b"keep")?;
            assert!(!select(&native, &old)?);
            let root = if custom {
                tmp.path().join("My vault")
            } else {
                old.join("vault")
            };
            let mut original = Library::open_writable(&root)?;
            let entry = Entry::new("note", "original");
            let id = entry.id.clone();
            original.put(entry)?;
            original.update_settings(serde_json::json!({"onboarded":true}))?;
            original.remember_location(&old)?;
            drop(original);
            let marker = read_marker(&root)?;
            let offline = tmp.path().join("offline");
            fs::rename(&root, &offline)?;
            assert!(select(&native, &old).is_err());
            assert!(!native.join(ADOPTED).exists());
            fs::rename(&offline, &root)?;
            for _ in 0..2 {
                assert!(select(&native, &old)?);
                let path = library_location(&old, Some(&docs))?;
                assert_eq!(path, root);
                assert_eq!(read_marker(&path)?, marker);
                assert!(Library::open(&path)?.get(&id).is_some());
                remember(&native)?;
            }
            assert_eq!(fs::read(docs.join("Resona/foreign"))?, b"keep");
            assert!(!docs.join("Resona (2)").exists());
            fs::rename(&root, &offline)?;
            assert!(route(&native, &old)?);
            assert!(select(&native, &old).is_err());
            fs::rename(&offline, &root)?;
            fs::remove_file(old.join("library-location.json"))?;
            assert!(route(&native, &old).is_err());
            assert!(select(&native, &old).is_err());
        }
        Ok(())
    }

    #[test]
    fn native_state_wins_even_if_the_electron_pointer_is_invalid() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let native = tmp.path().join("native");
        let old = tmp.path().join("old");
        fs::create_dir_all(&native)?;
        fs::create_dir_all(&old)?;
        fs::write(old.join("library-location.json"), b"broken")?;
        assert!(select(&native, &old).is_err());
        let root = tmp.path().join("native edits");
        let mut library = Library::open_writable(&root)?;
        library.remember_location(&native)?;
        assert!(!select(&native, &old)?);
        assert_eq!(library_location(&native, None)?, root);
        Ok(())
    }
}

#[cfg(all(windows, feature = "installed", not(feature = "test-channel")))]
pub(super) fn finish(path: &Path, library: &Library) -> Result<()> {
    use crate::updates::stable;
    use resona_library::{ImportSource, WindowsKeychain, library_location};
    if !stable::registered()? || !stable::legacy_present()? {
        return Ok(());
    }
    let old = electron_import_profile(false).context("Missing Electron profile")?;
    anyhow::ensure!(library.is_writable() && library_location(path, None)? == library.root());
    let _peer = if old != path {
        anyhow::ensure!(regular(&old)?.is_some_and(|m| m.is_dir()));
        Some(Claim::acquire(&old)?)
    } else {
        None
    };
    let source = ImportSource::from_folder(&old)?;
    anyhow::ensure!(source.matches_profile(&old)?);
    if source.root() != library.root().canonicalize()? {
        let previous = if source.protected() {
            let safe = WindowsKeychain::for_electron_import(&old, &source)?;
            Library::open_with_keychain(source.root(), &safe, false)?
        } else {
            Library::open(source.root())?
        };
        library.verify_electron_continuity(path, &previous)?;
    }
    anyhow::ensure!(source.matches_profile(&old)?);
    stable::finish(path, library.root(), source.root())
}
