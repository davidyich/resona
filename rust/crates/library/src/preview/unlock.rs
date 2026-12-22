//! Test's per-profile safeStorage envelope from desktop/library-storage.ts.
//! Cache only the authenticated source key. The editable preview derives its
//! own key and must never be used to unlock the original library.
use super::{Error, Keychain, Library, Result, Storage, atomic, directory, file, hash, optional};
use crate::crypto::{Key, direct_key};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const MAX_SIZE: u64 = 32_768;

pub(crate) struct TestUnlock {
    profile: PathBuf,
    safe: Box<dyn Keychain + Send + Sync>,
}

#[derive(Clone, PartialEq, Eq)]
struct Cache {
    path: PathBuf,
    fingerprint: String,
}

impl Cache {
    fn at(root: &Path, profile: &Path) -> Result<Self> {
        if !directory(root, false)? || !directory(profile, false)? {
            return Err(Error::Changed);
        }
        let source = root.canonicalize()?;
        let test = profile.canonicalize()?;
        if test.starts_with(&source) || source.starts_with(test.join("unlocks")) {
            return Err(Error::Inconsistent);
        }
        let dir = profile.join("unlocks");
        directory(&dir, false)?;
        let identity = hash(root.to_str().ok_or(Error::Inconsistent)?.as_bytes());
        let mut digest = Sha256::new();
        for name in [".resona-library", "master.key", ".resona-recovery"] {
            digest.update(name);
            if let Some(bytes) = optional(&root.join(name), MAX_SIZE)? {
                digest.update(bytes);
            }
        }
        Ok(Self {
            path: dir.join(identity),
            fingerprint: format!("{:x}", digest.finalize()),
        })
    }
    fn read(&self, safe: &dyn Keychain) -> Result<Zeroizing<String>> {
        #[derive(Deserialize)]
        struct Envelope<'a> {
            fingerprint: &'a str,
            key: &'a str,
        }
        let bytes = optional(&self.path, MAX_SIZE)?.ok_or(Error::Locked)?;
        let raw = Zeroizing::new(safe.decrypt_string(&bytes)?);
        let saved: Envelope<'_> = serde_json::from_str(&raw).map_err(|_| Error::Locked)?;
        if saved.fingerprint != self.fingerprint || direct_key(saved.key).is_none() {
            return Err(Error::Locked);
        }
        Ok(Zeroizing::new(saved.key.to_owned()))
    }
    fn write(&self, safe: &dyn Keychain, key: &Key) -> Result<()> {
        let text = Zeroizing::new(URL_SAFE_NO_PAD.encode(key.as_slice()));
        let raw = Zeroizing::new(format!(
            r#"{{"fingerprint":"{}","key":"{}"}}"#,
            self.fingerprint, *text
        ));
        let encrypted = safe.encrypt_string(&raw)?;
        if encrypted.is_empty()
            || encrypted.len() > MAX_SIZE as usize
            || encrypted
                .windows(text.len())
                .any(|part| part == text.as_bytes())
            || encrypted
                .windows(key.len())
                .any(|part| part == key.as_slice())
            || Zeroizing::new(safe.decrypt_string(&encrypted)?) != raw
        {
            return Err(Error::Locked);
        }
        directory(self.path.parent().ok_or(Error::Inconsistent)?, true)?;
        atomic(&self.path, &encrypted, true)
    }
}

impl Library {
    /// Caller holds the Test profile lease and, for full access to the
    /// original, the original writer lease. A manual password always overrides
    /// automatic unlock. An inaccessible cache never precludes manual recovery.
    pub fn open_test(
        root: &Path,
        profile: &Path,
        keychain: Option<Box<dyn Keychain + Send + Sync>>,
        password: Option<&str>,
        preview: bool,
    ) -> Result<Self> {
        let safe = keychain.as_ref().map(|safe| safe.as_ref() as &dyn Keychain);
        let protected = optional(&root.join("master.key"), MAX_SIZE)?
            .is_some_and(|bytes| !bytes.starts_with(b"resona/local-key/1\0"));
        let cache = if protected && safe.is_some() {
            Cache::at(root, profile).ok()
        } else {
            None
        };
        let remembered = if password.is_none() {
            cache
                .as_ref()
                .zip(safe)
                .and_then(|(c, keys)| c.read(keys).ok())
        } else {
            None
        };
        let cached = remembered.as_ref().map(|s| s.as_str());
        // Storage::unlock authenticates the key against encrypted metadata.
        let (source, remembered) = match Storage::unlock(root, !preview, password.or(cached), safe)
        {
            Err(Error::Authentication) if cached.is_some() => {
                (Storage::unlock(root, !preview, None, safe)?, false)
            }
            Ok(mut storage) if cached.is_some() => {
                storage.recovered = false;
                (storage, true)
            }
            result => (result?, false),
        };
        let recovery = source.recovered;
        let key = source.key.clone();
        let mut lib = if preview {
            Self::overlay(source, profile)?
        } else {
            Self::load(source)?
        };
        if let (Some(key), Some(cache), Some(safe)) = (key, cache, safe)
            && !remembered
            && Cache::at(root, profile).ok().as_ref() == Some(&cache)
            && cache.write(safe, &key).is_ok()
        {
            lib.storage.recovered = false;
        } else if preview {
            lib.storage.recovered = recovery;
        }
        if !preview && let Some(safe) = keychain {
            lib.test_unlock = Some(TestUnlock {
                profile: profile.to_owned(),
                safe,
            });
        }
        Ok(lib)
    }

    // Updating the archive password changes the recovery envelope, including
    // when the active original is open with the full writer lease.
    pub(crate) fn refresh_test_unlock(&mut self) {
        let Some(unlock) = self.test_unlock.as_ref() else {
            return;
        };
        if let Some(key) = self.storage.key.as_ref() {
            if let Ok(cache) = Cache::at(self.root(), &unlock.profile)
                && cache.write(&*unlock.safe, key).is_ok()
            {
                self.storage.recovered = false;
            }
        } else {
            let _ = self.forget_test_unlock(&unlock.profile);
        }
    }

    pub fn forget_test_unlock(&self, profile: &Path) -> Result<()> {
        self.ensure_primary()?;
        self.storage.assert_writable()?;
        if self.root().canonicalize()? != crate::library_location(profile, None)?.canonicalize()? {
            return Err(Error::Changed);
        }
        let cache = Cache::at(self.root(), profile)?;
        if file(&cache.path)?.is_some() {
            std::fs::remove_file(cache.path)?;
        }
        Ok(())
    }
}
