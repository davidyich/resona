use crate::{
    Error, Library, Result,
    crypto::{self, Key},
    entry::uuid,
};
use serde_json::Value;
mod conversion;
mod lease;
mod location;
#[cfg(any(test, target_os = "macos"))]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacKeychain;
#[cfg(windows)]
mod windows;
pub use conversion::Keychain;
pub use location::{ImportSource, library_destination, library_location, read_marker};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, Metadata},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
#[cfg(windows)]
pub use windows::WindowsKeychain;

const LEGACY: &[u8] = b"resona/local-key/1\0";

/// Bind every OS key store operation to the library selected by its owner.
/// Import sources are strictly read-only, including older markerless vaults.
#[cfg(any(windows, target_os = "macos"))]
enum KeychainRoot {
    Active(String),
    Original(ImportSource),
    #[cfg(target_os = "macos")]
    Staged(PathBuf, String),
}

#[cfg(any(windows, target_os = "macos"))]
impl KeychainRoot {
    fn verify(&self, profile: &Path, write: bool) -> Result<PathBuf> {
        let (root, id) = match self {
            Self::Active(id) => (library_location(profile, None)?, id),
            #[cfg(target_os = "macos")]
            Self::Staged(root, id) => (root.clone(), id),
            Self::Original(source) => {
                if write || !source.matches_device_profile(profile)? {
                    return Err(Error::Changed);
                }
                return Ok(source.root().to_owned());
            }
        };
        if read_marker(&root)? != *id {
            return Err(Error::Changed);
        }
        Ok(root)
    }
}

pub(crate) fn info(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(Error::Inconsistent);
                }
            }
            if meta.is_symlink() {
                return Err(Error::Inconsistent);
            }
            Ok(Some(meta))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn file(path: &Path) -> Result<Option<Metadata>> {
    match info(path)? {
        Some(m) if !m.is_file() => Err(Error::Inconsistent),
        value => Ok(value),
    }
}

pub(crate) fn directory(path: &Path, create: bool) -> Result<bool> {
    match info(path)? {
        Some(m) if m.is_dir() => Ok(true),
        Some(_) => Err(Error::Inconsistent),
        None if create => {
            let builder = &mut fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(path)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

// tempfile hands both paths to Win32 directly when it persists a file. The
// standard library's automatic long-path handling does not cover that call.
// Resolve only the existing parent, never a possibly absent destination.
pub(crate) fn persist_path(path: &Path) -> Result<std::borrow::Cow<'_, Path>> {
    #[cfg(windows)]
    if path.as_os_str().len() >= 240 || !path.is_absolute() {
        let parent = path.parent().ok_or(Error::Inconsistent)?;
        let name = path.file_name().ok_or(Error::Inconsistent)?;
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        return Ok(std::borrow::Cow::Owned(parent.canonicalize()?.join(name)));
    }
    Ok(std::borrow::Cow::Borrowed(path))
}

pub(crate) fn atomic(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    file(path)?;
    let path = persist_path(path)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::Inconsistent)?)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    if replace {
        temp.persist(path)
    } else {
        temp.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn optional(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    if let Some(meta) = file(path)? {
        if meta.len() > max {
            return Err(Error::Inconsistent);
        }
        Ok(Some(fs::read(path)?))
    } else {
        Ok(None)
    }
}

fn metadata_name(name: &str) -> bool {
    uuid(name)
        || matches!(name, "settings" | "digest-daily" | "digest-weekly")
        || name
            .strip_prefix("sync-")
            .is_some_and(|s| crate::sync::hex(s, 64))
}

pub(crate) struct Storage {
    pub(crate) lease: Option<std::sync::Arc<lease::WriteLease>>,
    pub root: PathBuf,
    pub writable: bool,
    pub recovered: bool,
    pub key: Option<Key>,
    master: Option<Vec<u8>>,
    marker: Option<Vec<u8>>,
    revisions: BTreeMap<String, [u8; 32]>,
}

impl Storage {
    pub fn reader(&self) -> Self {
        Self {
            lease: None,
            root: self.root.clone(),
            writable: false,
            recovered: self.recovered,
            key: self.key.clone(),
            master: self.master.clone(),
            marker: self.marker.clone(),
            revisions: BTreeMap::new(),
        }
    }

    pub fn open(root: &Path, writable: bool, password: Option<&str>) -> Result<Self> {
        Self::unlock(root, writable, password, None)
    }

    pub(crate) fn unlock(
        root: &Path,
        writable: bool,
        password: Option<&str>,
        safe: Option<&dyn Keychain>,
    ) -> Result<Self> {
        if writable && info(root)?.is_none() {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.recursive(true).create(root)?;
        }
        if !directory(root, false)? || (!writable && info(&root.join(".resona-convert"))?.is_some())
        {
            return Err(Error::Inconsistent);
        }
        let marker = optional(&root.join(".resona-library"), 36)?;
        if marker
            .as_deref()
            .is_some_and(|v| !std::str::from_utf8(v).is_ok_and(uuid))
        {
            return Err(Error::Inconsistent);
        }
        let master = optional(&root.join("master.key"), 32768)?;
        let mut storage = Self {
            lease: None,
            root: root.to_owned(),
            writable,
            recovered: password.is_some(),
            key: None,
            master,
            marker,
            revisions: BTreeMap::new(),
        };
        if let Some(password) = password {
            let sample = storage.auth_sample()?;
            if let Some(key) = crypto::direct_key(password)
                && crypto::unseal(&key, &sample.0, &sample.1).is_ok()
            {
                storage.key = Some(key);
            } else {
                let recovery = optional(&root.join(".resona-recovery"), 32768)?
                    .ok_or(Error::Authentication)?;
                let key = crypto::recover_key(password, &recovery)?;
                crypto::unseal(&key, &sample.0, &sample.1)?;
                storage.key = Some(key);
            }
        } else if let Some(master) = &storage.master {
            storage.key = Some(if let Some(key) = master.strip_prefix(LEGACY) {
                Key::new(key.try_into().map_err(|_| Error::Inconsistent)?)
            } else {
                conversion::system_key(safe.ok_or(Error::Locked)?, master)?
            });
        }
        if writable {
            storage.recover()?;
            if storage
                .master
                .as_ref()
                .is_some_and(|v| v.starts_with(LEGACY))
            {
                storage.convert(None)?;
            }
        }
        Ok(storage)
    }

    fn auth_sample(&self) -> Result<(String, Vec<u8>)> {
        if let Some(bytes) = optional(&self.root.join("settings.box"), u64::MAX)? {
            return Ok(("settings".into(), bytes));
        }
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            let filename = item.file_name();
            if let Some(name) = filename.to_str().and_then(|s| s.strip_suffix(".box"))
                && metadata_name(name)
                && file(&item.path())?.is_some()
            {
                return Ok((name.into(), fs::read(item.path())?));
            }
        }
        Err(Error::Authentication)
    }

    pub fn metadata(&self) -> Result<Vec<String>> {
        let mut names = vec![];
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            let Ok(filename) = item.file_name().into_string() else {
                continue;
            };
            if uuid(&filename) {
                if !directory(&item.path(), false)? {
                    return Err(Error::Inconsistent);
                }
                continue;
            }
            let encrypted = filename.ends_with(".box");
            let Some(name) = filename
                .strip_suffix(".box")
                .or_else(|| filename.strip_suffix(".json"))
            else {
                continue;
            };
            if !metadata_name(name) {
                if encrypted {
                    return Err(Error::Inconsistent);
                }
                continue;
            }
            if encrypted && !self.encrypted() {
                return Err(Error::Locked);
            }
            if encrypted != self.encrypted() || file(&item.path())?.is_none() {
                return Err(Error::Inconsistent);
            }
            names.push(name.into());
        }
        Ok(names)
    }

    pub fn encrypted(&self) -> bool {
        self.key.is_some()
    }

    pub fn assert_current(&self) -> Result<()> {
        #[cfg(unix)]
        if let Some(lease) = &self.lease
            && !lease.matches(&self.root)?
        {
            return Err(Error::Changed);
        }
        if !directory(&self.root, false)?
            || info(&self.root.join(".resona-convert"))?.is_some()
            || optional(&self.root.join(".resona-library"), 36)? != self.marker
            || optional(&self.root.join("master.key"), 32768)? != self.master
        {
            return Err(Error::Changed);
        }
        Ok(())
    }

    pub fn assert_writable(&self) -> Result<()> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        self.assert_current()
    }

    pub fn path(&self, name: &str) -> PathBuf {
        if self.encrypted() {
            self.root.join(format!("{name}.box"))
        } else if metadata_name(name) {
            self.root.join(format!("{name}.json"))
        } else {
            self.root.join(name)
        }
    }

    pub fn decode(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<u8>> {
        match &self.key {
            Some(key) => crypto::unseal(key, name, &bytes),
            None => Ok(bytes),
        }
    }

    pub fn read_json(&mut self, name: &str) -> Result<Value> {
        if !metadata_name(name) {
            return Err(Error::Inconsistent);
        }
        let raw = optional(&self.path(name), u64::MAX)?.ok_or(Error::NotFound)?;
        let digest = Sha256::digest(&raw).into();
        let data = serde_json::from_slice(&self.decode(name, raw)?)?;
        self.revisions.insert(name.into(), digest);
        Ok(data)
    }

    fn verified(&self, name: &str) -> Result<bool> {
        self.assert_writable()?;
        self.check_revision(name)
    }

    fn check_revision(&self, name: &str) -> Result<bool> {
        if !metadata_name(name) {
            return Err(Error::Inconsistent);
        }
        let current =
            optional(&self.path(name), u64::MAX)?.map(|raw| <[u8; 32]>::from(Sha256::digest(raw)));
        if current.as_ref() != self.revisions.get(name) {
            return Err(Error::Changed);
        }
        Ok(current.is_some())
    }

    pub fn write_digest(&mut self, name: &str, key: &str) -> Result<()> {
        // Existing digests are loaded lazily. Do not refresh an observed
        // revision here, or a stale writer could undo a newer run.
        self.assert_writable()?;
        if !self.revisions.contains_key(name) && file(&self.path(name))?.is_some() {
            self.read_json(name)?;
        }
        self.write_json(name, &serde_json::json!({"key":key}))
    }

    pub fn write_json(&mut self, name: &str, value: &impl serde::Serialize) -> Result<()> {
        let existing = self.verified(name)?;
        let bytes = serde_json::to_vec(value)?;
        let raw = match &self.key {
            Some(key) => crypto::seal(key, name, &bytes)?,
            None => bytes,
        };
        atomic(&self.path(name), &raw, existing)?;
        self.revisions
            .insert(name.into(), Sha256::digest(raw).into());
        Ok(())
    }

    pub fn remove_json(&mut self, name: &str) -> Result<()> {
        if !self.verified(name)? {
            return Err(Error::Changed);
        }
        fs::remove_file(self.path(name))?;
        self.revisions.remove(name);
        Ok(())
    }
}

impl Library {
    pub fn use_archive_password(&mut self, password: &str) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        let key = self.storage.key.as_ref().ok_or(Error::Locked)?;
        let bytes = crypto::wrap_key(password, key)?;
        self.storage.assert_writable()?;
        atomic(&self.root().join(".resona-recovery"), &bytes, true)?;
        #[cfg(feature = "test-channel")]
        self.refresh_test_unlock();
        Ok(())
    }
}
