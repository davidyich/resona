//! Two-format journal compatible with desktop/library-storage.ts. The atomic
//! master.key transition is the commit point. Never delete an obsolete copy
//! until the entire inventory and every committed source have been checked.

use super::{LEGACY, Storage, atomic, directory, file, metadata_name, optional};
use crate::{
    Error, Library, Result,
    crypto::{self, Key, hash, seal, unseal},
    entry::{audio_name, uuid},
    media::{attachment_name, managed_transcript},
    mirrors::{managed_dir, managed_file},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

const JOURNAL: &str = ".resona-convert";
const RECOVERY: &str = ".resona-recovery";

/// The platform adapter must use the same OS identity and string envelope as
/// Electron safeStorage. Never substitute plaintext if the store is unavailable.
pub trait Keychain {
    fn encrypt_string(&self, value: &str) -> Result<Vec<u8>>;
    fn decrypt_string(&self, bytes: &[u8]) -> Result<String>;
}

pub(super) fn system_key(safe: &dyn Keychain, bytes: &[u8]) -> Result<Key> {
    let encoded = Zeroizing::new(safe.decrypt_string(bytes)?);
    let mut key = Key::default();
    let n = STANDARD
        .decode_slice(encoded.as_bytes(), key.as_mut())
        .map_err(|_| Error::Locked)?;
    if n != 32 {
        return Err(Error::Locked);
    }
    Ok(key)
}

pub(super) fn protect(safe: &dyn Keychain, key: &Key) -> Result<Vec<u8>> {
    let encoded = Zeroizing::new(STANDARD.encode(key.as_slice()));
    let bytes = safe.encrypt_string(&encoded)?;
    if bytes.is_empty()
        || bytes.len() > 32768
        || bytes.starts_with(LEGACY)
        || bytes == encoded.as_bytes()
        || bytes == key.as_slice()
        || system_key(safe, &bytes)? != *key
    {
        return Err(Error::Locked);
    }
    Ok(bytes)
}

fn private_name(name: &str) -> String {
    format!("Objects/resona-{}", hash(name))
}

fn valid_markdown(name: &str) -> bool {
    let mut parts = name.split('/');
    !name.contains(['\\', ':', '\0'])
        && parts.next() == Some("Objects")
        && parts.next().is_some_and(managed_dir)
        && parts.next().is_some_and(managed_file)
        && parts.next().is_none()
}

fn media(name: &str) -> Option<(&str, &str)> {
    name.split_once('/').filter(|(id, file)| {
        uuid(id) && (audio_name(file) || attachment_name(file) || *file == "transcript.txt")
    })
}

fn is_text(name: &str) -> bool {
    media(name).is_some_and(|(_, file)| file == "transcript.txt")
}

fn physical(name: &str, encrypted: bool) -> String {
    if is_text(name) {
        return name.into();
    }
    if encrypted {
        if valid_markdown(name) {
            format!("{}.box", private_name(name))
        } else {
            format!("{name}.box")
        }
    } else if metadata_name(name) {
        format!("{name}.json")
    } else {
        name.into()
    }
}

fn encode(key: Option<&Key>, name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let Some(key) = key else {
        return Ok(data.to_vec());
    };
    if valid_markdown(name) {
        let raw = [name.as_bytes(), &[0], data].concat();
        seal(key, &private_name(name), &raw)
    } else {
        seal(key, name, data)
    }
}

fn decode(key: Option<&Key>, name: &str, bytes: Vec<u8>) -> Result<Vec<u8>> {
    let Some(key) = key else { return Ok(bytes) };
    if !valid_markdown(name) {
        return unseal(key, name, &bytes);
    }
    let data = unseal(key, &private_name(name), &bytes)?;
    let prefix = format!("{name}\0");
    Ok(data
        .strip_prefix(prefix.as_bytes())
        .ok_or(Error::Inconsistent)?
        .to_vec())
}

fn opaque_object(key: &Key, path: &Path) -> Result<String> {
    let name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or(Error::Inconsistent)?;
    let bytes = optional(path, u64::MAX)?.ok_or(Error::Inconsistent)?;
    let logical = format!("Objects/{name}");
    let raw = unseal(key, &logical, &bytes)?;
    let end = raw
        .iter()
        .position(|b| *b == 0)
        .ok_or(Error::Inconsistent)?;
    let name = std::str::from_utf8(&raw[..end]).map_err(|_| Error::Inconsistent)?;
    if !valid_markdown(name) || private_name(name) != logical {
        return Err(Error::Inconsistent);
    }
    Ok(name.into())
}

impl Storage {
    fn inventory(&self) -> Result<Vec<String>> {
        self.assert_current()?;
        let mut files = self.metadata()?;
        for entry in fs::read_dir(&self.root)? {
            let item = entry?;
            let Ok(id) = item.file_name().into_string() else {
                continue;
            };
            if uuid(&id) {
                files.extend(
                    self.recording_files(&id)?
                        .iter()
                        .map(|name| format!("{id}/{name}")),
                )
            }
        }
        let root = self.root.join("Objects");
        if directory(&root, false)? {
            for item in fs::read_dir(&root)? {
                let item = item?;
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                if name
                    .strip_prefix("resona-")
                    .and_then(|s| s.strip_suffix(".box"))
                    .is_some_and(|s| crate::sync::hex(s, 64))
                {
                    files.push(opaque_object(
                        self.key.as_ref().ok_or(Error::Inconsistent)?,
                        &item.path(),
                    )?);
                } else if managed_dir(&name) && directory(&item.path(), false)? {
                    for entry in fs::read_dir(item.path())? {
                        let entry = entry?;
                        let Ok(filename) = entry.file_name().into_string() else {
                            continue;
                        };
                        if !managed_file(filename.strip_suffix(".box").unwrap_or(&filename)) {
                            continue;
                        }
                        let logical = format!("Objects/{name}/{filename}");
                        if self.encrypted()
                            || !valid_markdown(&logical)
                            || file(&entry.path())?.is_none()
                        {
                            return Err(Error::Inconsistent);
                        }
                        files.push(logical);
                    }
                }
            }
        }
        files.sort();
        Ok(files)
    }

    fn validate_path(&self, name: &str, create: bool) -> Result<()> {
        if metadata_name(name) {
            return Ok(());
        }
        if let Some((id, _)) = media(name) {
            if !directory(&self.root.join(id), false)? {
                return Err(Error::Inconsistent);
            }
        } else if valid_markdown(name) {
            let objects = self.root.join("Objects");
            if !directory(&objects, false)? {
                return Err(Error::Inconsistent);
            }
            let parent = self.root.join(name).parent().unwrap().to_path_buf();
            if !directory(&parent, create)? && !self.encrypted() {
                return Err(Error::Inconsistent);
            }
        } else {
            return Err(Error::Inconsistent);
        }
        Ok(())
    }

    fn read_committed(&self, name: &str) -> Result<Vec<u8>> {
        let path = self.root.join(physical(name, self.encrypted()));
        let bytes = optional(&path, u64::MAX)?.ok_or(Error::Inconsistent)?;
        if let Some(expected) = self.revisions.get(name)
            && <[u8; 32]>::from(Sha256::digest(&bytes)) != *expected
        {
            return Err(Error::Changed);
        }
        let raw = decode(self.key.as_ref(), name, bytes)?;
        if metadata_name(name) {
            let doc: Value = serde_json::from_slice(&raw)?;
            if !doc.is_object() || (uuid(name) && doc["id"] != name) {
                return Err(Error::Inconsistent);
            }
        }
        Ok(raw)
    }

    fn verify_text(&self, name: &str) -> Result<()> {
        let (id, _) = media(name).ok_or(Error::Inconsistent)?;
        let path = self.root.join(name);
        if (!self.encrypted() || file(&path)?.is_some()) && !managed_transcript(&path, id)? {
            return Err(Error::Inconsistent);
        }
        Ok(())
    }

    pub(super) fn recover(&self) -> Result<()> {
        let journal = self.root.join(JOURNAL);
        let Some(bytes) = optional(&journal, u64::MAX)? else {
            return Ok(());
        };
        if !self.writable || self.encrypted() != self.master.is_some() {
            return Err(Error::Inconsistent);
        }
        let names: Vec<String> = serde_json::from_slice(&bytes)?;
        let mut obsolete = BTreeSet::new();
        let mut folders = BTreeSet::new();
        for name in &names {
            self.validate_path(name, false)?;
            if is_text(name) {
                self.verify_text(name)?;
                if self.encrypted() {
                    obsolete.insert(self.root.join(name));
                }
            } else {
                self.read_committed(name)?;
                let other = self.root.join(physical(name, !self.encrypted()));
                file(&other)?;
                if self.encrypted() && valid_markdown(name) {
                    folders.insert(other.parent().unwrap().to_path_buf());
                }
                obsolete.insert(other);
            }
        }
        if optional(&self.root.join("master.key"), 32768)? != self.master
            || fs::read(&journal)? != bytes
        {
            return Err(Error::Changed);
        }
        for path in obsolete {
            if file(&path)?.is_some() {
                fs::remove_file(path)?;
            }
        }
        fs::remove_file(journal)?;
        for path in folders {
            // Generated type folders may contain the user's own Markdown.
            let _ = fs::remove_dir(path);
        }
        Ok(())
    }

    pub(super) fn convert(&mut self, target: Option<(Key, Vec<u8>)>) -> Result<()> {
        self.convert_using(target, |path, data| atomic(path, data, false))
    }

    fn convert_using(
        &mut self,
        target: Option<(Key, Vec<u8>)>,
        mut write: impl FnMut(&Path, &[u8]) -> Result<()>,
    ) -> Result<()> {
        self.assert_writable()?;
        let encrypted = target.is_some();
        if self.encrypted() == encrypted {
            return Ok(());
        }
        if self.encrypted() && self.master.is_none() {
            return Err(Error::Locked);
        }
        let names = self.inventory()?;
        for name in &names {
            self.validate_path(name, !encrypted)?;
            if is_text(name) {
                self.verify_text(name)?;
            } else if file(&self.root.join(physical(name, encrypted)))?.is_some() {
                return Err(Error::Inconsistent);
            }
        }
        let journal = self.root.join(JOURNAL);
        write(&journal, &serde_json::to_vec(&names)?)?;
        let mut written = Vec::<PathBuf>::new();
        let mut revisions = BTreeMap::new();
        let mut commit = || -> Result<()> {
            let key = target.as_ref().map(|(key, _)| key);
            for name in &names {
                if is_text(name) {
                    continue;
                }
                let raw = self.read_committed(name)?;
                let path = self.root.join(physical(name, encrypted));
                let data = encode(key, name, &raw)?;
                write(&path, &data)?;
                written.push(path.clone());
                let saved = optional(&path, u64::MAX)?.ok_or(Error::Inconsistent)?;
                if self.revisions.contains_key(name) {
                    revisions.insert(name.clone(), Sha256::digest(&saved).into());
                }
                if decode(key, name, saved)? != raw {
                    return Err(Error::Inconsistent);
                }
            }
            let master = self.root.join("master.key");
            if optional(&master, 32768)? != self.master {
                return Err(Error::Changed);
            }
            if let Some((_, bytes)) = &target {
                write(&master, bytes)?;
            } else {
                fs::remove_file(master)?;
            }
            Ok(())
        };
        if let Err(error) = commit() {
            for path in written {
                fs::remove_file(path)?
            }
            fs::remove_file(journal)?;
            return Err(error);
        }
        (self.key, self.master) = target.unzip();
        self.revisions = revisions;
        self.recover()?;
        if !encrypted && file(&self.root.join(RECOVERY))?.is_some() {
            fs::remove_file(self.root.join(RECOVERY))?
        }
        Ok(())
    }
}

impl Library {
    pub fn open_with_keychain(
        root: impl AsRef<Path>,
        safe: &dyn Keychain,
        writable: bool,
    ) -> Result<Self> {
        Self::load(Storage::unlock(root.as_ref(), writable, None, Some(safe))?)
    }

    pub fn managed_files(&self) -> Result<Vec<String>> {
        let mut names: Vec<_> = self
            .storage
            .inventory()?
            .iter()
            .map(|n| physical(n, self.encrypted()))
            .collect();
        for name in ["master.key", RECOVERY] {
            if file(&self.root().join(name))?.is_some() {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    /// The caller can display a password before enabling protection. Creating
    /// the draft does not change any files or touch the system key store.
    pub fn library_password(&self) -> Result<Zeroizing<String>> {
        self.ensure_primary()?;
        if let Some(password) = self.local_password() {
            return Ok(password);
        }
        if let Some(password) = self.archive_password() {
            return Ok(Zeroizing::new(password.into()));
        }
        Ok(Zeroizing::new(
            URL_SAFE_NO_PAD.encode(crypto::random::<32>()?),
        ))
    }

    /// An older local library and its connected archive can have different
    /// passwords. Each copy action must return the password for its own data.
    pub fn connected_archive_password(&self) -> Result<Zeroizing<String>> {
        self.ensure_primary()?;
        self.archive_password()
            .map(|s| Zeroizing::new(s.to_owned()))
            .ok_or(Error::Locked)
    }

    pub(super) fn local_password(&self) -> Option<Zeroizing<String>> {
        let key = self.storage.key.as_ref()?;
        if let Ok(Some(record)) = optional(&self.root().join(RECOVERY), 32768)
            && let Ok(shared) = crypto::shared_password(&record, key)
        {
            return Some(shared);
        }
        Some(Zeroizing::new(URL_SAFE_NO_PAD.encode(key.as_slice())))
    }

    fn archive_password(&self) -> Option<&str> {
        let prefs = self.settings();
        if prefs["encrypted"] == false || !prefs["repo"].as_str().is_some_and(|s| !s.is_empty()) {
            return None;
        }
        prefs["keys"]["passphrase"]
            .as_str()
            .filter(|s| !s.is_empty())
    }

    pub fn enable_encryption(&mut self, safe: &dyn Keychain, draft: Option<&str>) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        if let Some(key) = &self.storage.key {
            let protected = protect(safe, key)?;
            self.storage.assert_writable()?;
            atomic(
                &self.root().join("master.key"),
                &protected,
                self.storage.master.is_some(),
            )?;
            self.storage.master = Some(protected);
        } else {
            let key = if let Some(key) = self.archive_password().and_then(crypto::direct_key) {
                key
            } else if let Some(password) = draft {
                crypto::direct_key(password).ok_or(Error::Authentication)?
            } else {
                Key::new(crypto::random::<32>()?)
            };
            let protected = protect(safe, &key)?;
            self.storage.convert(Some((key, protected)))?;
            self.digests.clear();
        }
        self.transcript_errors.clear();
        self.storage.recovered = false;
        self.revision += 1;
        if let Some(password) = self
            .archive_password()
            .map(|s| Zeroizing::new(s.to_owned()))
            && crypto::direct_key(&password).as_ref() != self.storage.key.as_ref()
        {
            self.use_archive_password(&password)?;
        }
        #[cfg(feature = "test-channel")]
        self.refresh_test_unlock();
        Ok(())
    }

    pub fn disable_encryption(&mut self) -> Result<()> {
        self.ensure_primary()?;
        self.storage.convert(None)?;
        self.storage.recovered = false;
        self.revision += 1;
        self.digests.clear();
        #[cfg(feature = "test-channel")]
        self.refresh_test_unlock();
        self.refresh_mirrors();
        Ok(())
    }
}
