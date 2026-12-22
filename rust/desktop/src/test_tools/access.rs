//! Test update access is independent of sync secrets. The existing Electron
//! envelope is migrated as ciphertext only after a successful unseal.
use crate::Profile;
use anyhow::{Context, Result, ensure};
use resona_library::Keychain;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const NAME: &str = "test-update-access";

pub(super) fn regular(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    meta.file_attributes() & 0x400 == 0,
                    "Invalid Test data link"
                );
            }
            ensure!(!meta.is_symlink(), "Invalid Test data link");
            Ok(Some(meta))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn saved_file(path: &Path) -> Result<bool> {
    let Some(parent) = path.parent() else {
        anyhow::bail!("Invalid access file")
    };
    if let Some(dir) = regular(parent)? {
        ensure!(dir.is_dir(), "Invalid access directory");
    }
    Ok(match regular(path)? {
        Some(meta) => {
            ensure!(meta.is_file(), "Invalid access file");
            true
        }
        None => false,
    })
}

pub(super) fn remove(path: &Path) -> Result<()> {
    if saved_file(path)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) struct Access {
    pub(super) file: PathBuf,
    legacy: PathBuf,
}
impl Access {
    pub(super) fn new(profile: &Profile) -> Self {
        let path = profile.path();
        let directory = if cfg!(windows) && !profile.custom() {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("Resona Test Access"))
        } else {
            None
        };
        Self::at(path, directory.as_deref().unwrap_or(path))
    }

    pub(super) fn at(profile: &Path, directory: &Path) -> Self {
        Self {
            file: directory.join(NAME),
            legacy: profile.join(NAME),
        }
    }

    fn source(&self) -> Result<Option<&Path>> {
        Ok(if saved_file(&self.file)? {
            Some(&self.file)
        } else if self.legacy != self.file && saved_file(&self.legacy)? {
            Some(&self.legacy)
        } else {
            None
        })
    }

    pub(super) fn saved(&self) -> bool {
        self.source().ok().flatten().is_some()
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        ensure!(
            !data.is_empty() && data.len() <= 32768,
            "Invalid update credential"
        );
        let parent = self.file.parent().context("Missing Test profile")?;
        saved_file(&self.file)?;
        if regular(parent)?.is_none() {
            let dir = &mut fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                dir.mode(0o700);
            }
            dir.create(parent)?;
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(data)?;
        file.as_file().sync_all()?;
        file.persist(&self.file)?;
        if self.legacy != self.file {
            remove(&self.legacy)?;
        }
        Ok(())
    }

    pub(super) fn valid(value: &str) -> bool {
        !value.is_empty()
            && value.encode_utf16().count() <= 1024
            && !value.chars().any(|c| c.is_whitespace() || c == '\u{feff}')
    }

    pub(super) fn save(&self, value: &str, keys: &dyn Keychain) -> Result<()> {
        ensure!(Self::valid(value), "Check your GitHub token.");
        self.write(&keys.encrypt_string(value)?)
    }

    pub(super) fn clear(&self) -> Result<()> {
        if self.file != self.legacy {
            remove(&self.legacy)?;
        }
        remove(&self.file)
    }

    pub(super) fn token(&self, keys: &dyn Keychain) -> Result<Option<String>> {
        let Some(path) = self.source()? else {
            return Ok(None);
        };
        ensure!(
            fs::metadata(path)?.len() <= 32768,
            "Invalid update credential"
        );
        let bytes = fs::read(path)?;
        let value = keys.decrypt_string(&bytes)?;
        ensure!(!value.is_empty(), "Empty update credential");
        if path != self.file {
            let _ = self.write(&bytes);
        }
        Ok(Some(value))
    }
}

pub(super) fn clear_cache(profile: &Path) -> Result<()> {
    crate::updates::clear_cache(profile)
}
