//! Wire compatibility for Electron 45 safeStorage on macOS.
//! The legacy Chromium envelope is used only around the base64 library key.
//! Library records themselves are authenticated independently by AES-GCM.
use crate::{Error, Result};
use aes::Aes128;
use base64::{Engine, engine::general_purpose::STANDARD};
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use zeroize::Zeroizing;

const PREFIX: &[u8] = b"v10";
const IV: [u8; 16] = [b' '; 16];

fn derive(password: &[u8]) -> Result<Zeroizing<[u8; 16]>> {
    if password.is_empty() {
        return Err(Error::Locked);
    }
    let mut key = Zeroizing::new([0u8; 16]);
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", 1003, key.as_mut());
    Ok(key)
}

fn encrypt(password: &[u8], value: &str) -> Result<Vec<u8>> {
    let key = derive(password)?;
    let mut out = vec![0; PREFIX.len() + value.len() + 16];
    out[..PREFIX.len()].copy_from_slice(PREFIX);
    let encrypted = cbc::Encryptor::<Aes128>::new((&*key).into(), (&IV).into())
        .encrypt_padded_b2b_mut::<Pkcs7>(value.as_bytes(), &mut out[PREFIX.len()..])
        .map_err(|_| Error::Locked)?;
    let length = PREFIX.len() + encrypted.len();
    out.truncate(length);
    Ok(out)
}

fn decrypt(password: &[u8], data: &[u8]) -> Result<String> {
    let key = derive(password)?;
    let bytes = data
        .strip_prefix(PREFIX)
        .filter(|b| !b.is_empty() && b.len().is_multiple_of(16))
        .ok_or(Error::Locked)?;
    let mut plain = Zeroizing::new(bytes.to_vec());
    let result = cbc::Decryptor::<Aes128>::new((&*key).into(), (&IV).into())
        .decrypt_padded_mut::<Pkcs7>(&mut plain)
        .map_err(|_| Error::Locked)?;
    std::str::from_utf8(result)
        .map(str::to_owned)
        .map_err(|_| Error::Locked)
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use crate::storage::KeychainRoot;
    use crate::{Keychain, Library, crypto::random, library_location, read_marker, storage::file};
    use security_framework::os::macos::{keychain::SecKeychain, passwords::find_generic_password};
    use security_framework_sys::base::{errSecDuplicateItem, errSecItemNotFound};
    use std::path::{Path, PathBuf};

    #[cfg(test)]
    mod import_tests;

    pub struct MacKeychain {
        profile: PathBuf,
        binding: KeychainRoot,
        account: String,
        service: String,
        legacy_account: Option<&'static str>,
        recovered: bool,
        #[cfg(test)]
        keychain: Option<SecKeychain>,
    }
    impl MacKeychain {
        pub fn for_profile(profile: &Path, product: &str) -> Result<Self> {
            if !matches!(product, "Resona" | "Resona Test") {
                return Err(Error::Locked);
            }
            let root = library_location(profile, None)?;
            let library_id = read_marker(&root)?;
            // Alternate profiles (including isolated test fixtures) never look
            // up or replace the installed app's Keychain item.
            let installed = std::env::var_os("HOME").map(|p| {
                PathBuf::from(p)
                    .join("Library/Application Support")
                    .join(product)
            });
            let original =
                installed.as_deref() == Some(profile) && !Library::is_imported_copy(profile)?;
            let account = if original {
                product.to_owned()
            } else {
                format!("{product} {library_id}")
            };
            Ok(Self {
                profile: profile.to_owned(),
                binding: KeychainRoot::Active(library_id),
                service: format!("{account} Safe Storage"),
                account: if original && product == "Resona" {
                    "Resona Key".into()
                } else {
                    account
                },
                legacy_account: (original && product == "Resona").then_some("Resona"),
                recovered: false,
                #[cfg(test)]
                keychain: None,
            })
        }
        pub fn for_electron_import(profile: &Path, source: &crate::ImportSource) -> Result<Self> {
            let installed = PathBuf::from(std::env::var_os("HOME").ok_or(Error::Locked)?)
                .join("Library/Application Support/Resona");
            Self::for_electron_at(profile, source, &installed)
        }
        fn for_electron_at(
            profile: &Path,
            source: &crate::ImportSource,
            installed: &Path,
        ) -> Result<Self> {
            if installed != profile || !source.matches_device_profile(profile)? {
                return Err(Error::Changed);
            }
            Ok(Self {
                profile: profile.to_owned(),
                binding: KeychainRoot::Original(source.clone()),
                account: "Resona Key".into(),
                service: "Resona Safe Storage".into(),
                legacy_account: Some("Resona"),
                recovered: false,
                #[cfg(test)]
                keychain: None,
            })
        }
        /// A copy has its own identity before the profile pointer is switched.
        /// Use exactly the account that for_profile will select on relaunch.
        pub fn for_imported_copy(profile: &Path, root: &Path, product: &str) -> Result<Self> {
            if root.parent() != Some(profile) || !matches!(product, "Resona" | "Resona Test") {
                return Err(Error::Changed);
            }
            let library_id = read_marker(root)?;
            Ok(Self {
                profile: profile.to_owned(),
                account: format!("{product} {library_id}"),
                service: format!("{product} {library_id} Safe Storage"),
                legacy_account: None,
                binding: KeychainRoot::Staged(root.to_owned(), library_id),
                recovered: false,
                #[cfg(test)]
                keychain: None,
            })
        }
        /// Recover only an earlier local copy that still carries Electron's
        /// exact system envelope after the native UUID item returned `Locked`.
        /// The caller already owns `open_exclusive`.
        /// No key file or Keychain item is rewritten; saving is an explicit action.
        pub fn open_electron_copy(profile: &Path, root: &Path, electron: &Path) -> Result<Library> {
            let installed = PathBuf::from(std::env::var_os("HOME").ok_or(Error::Locked)?)
                .join("Library/Application Support/Resona");
            Self::open_electron_copy_using(profile, root, electron, &installed, |safe| safe)
        }
        fn open_electron_copy_using(
            profile: &Path,
            root: &Path,
            electron: &Path,
            installed: &Path,
            configure: impl FnOnce(Self) -> Self,
        ) -> Result<Library> {
            let open = || {
                if electron != installed
                    || library_location(profile, None).map_err(|_| Error::Locked)? != root
                    || !Library::is_imported_copy(profile).map_err(|_| Error::Locked)?
                    || Library::library_history(profile)
                        .map_err(|_| Error::Locked)?
                        .is_empty()
                {
                    return Err(Error::Locked);
                }
                let id = read_marker(root).map_err(|_| Error::Locked)?;
                // A missing former installation is not a changed active copy.
                // Preserve password recovery when its old pointer is unusable.
                let source =
                    crate::ImportSource::from_folder(electron).map_err(|_| Error::Locked)?;
                if root.canonicalize()? == source.root() {
                    return Err(Error::Locked);
                }
                let envelope = crate::storage::optional(&root.join("master.key"), 32768)?
                    .filter(|bytes| !bytes.is_empty())
                    .ok_or(Error::Locked)?;
                if crate::storage::optional(&source.root().join("master.key"), 32768)?.as_ref()
                    != Some(&envelope)
                {
                    return Err(Error::Locked);
                }
                let safe = configure(Self::for_electron_at(electron, &source, installed)?);
                let mut library = Library::open_with_keychain(root, &safe, true)?;
                // Keychain can wait for user input. Do not retain access if a
                // selected library, source identity or either envelope changed.
                if library_location(profile, None)? != root
                    || read_marker(root)? != id
                    || !Library::is_imported_copy(profile)?
                    || !source.matches_device_profile(electron)?
                    || crate::storage::optional(&root.join("master.key"), 32768)?.as_ref()
                        != Some(&envelope)
                    || crate::storage::optional(&source.root().join("master.key"), 32768)?.as_ref()
                        != Some(&envelope)
                {
                    return Err(Error::Changed);
                }
                library.storage.recovered = true;
                Ok(library)
            };
            open().map_err(|error| match error {
                Error::Changed => Error::Changed,
                _ => Error::Locked,
            })
        }
        pub fn remember_unlocked(profile: &Path, product: &str, lib: &mut Library) -> Result<()> {
            Self::for_profile(profile, product)?.remember(lib)
        }
        fn remember(mut self, lib: &mut Library) -> Result<()> {
            if !lib.recovered()
                || !lib.encrypted()
                || lib.root() != library_location(&self.profile, None)?
            {
                return Err(Error::Changed);
            }
            self.recovered = true;
            lib.enable_encryption(&self, None)
        }
        fn explicit_keychain(&self) -> Option<&SecKeychain> {
            #[cfg(test)]
            {
                self.keychain.as_ref()
            }
            #[cfg(not(test))]
            None
        }
        fn password(&self, create: bool) -> Result<Zeroizing<Vec<u8>>> {
            let root = self.binding.verify(&self.profile, create)?;
            let explicit = self.explicit_keychain();
            let lookup_account = |account: &str| {
                find_generic_password(explicit.map(std::slice::from_ref), &self.service, account)
                    .map(|(bytes, _)| Zeroizing::new(bytes.to_vec()))
            };
            let lookup = || match lookup_account(&self.account) {
                Err(error) if error.code() == errSecItemNotFound => {
                    if let Some(account) = self.legacy_account {
                        lookup_account(account)
                    } else {
                        Err(error)
                    }
                }
                result => result,
            };
            match lookup() {
                Ok(secret) => return Ok(secret),
                Err(error) if error.code() == errSecItemNotFound && create => {}
                Err(_) => return Err(Error::Locked),
            }
            if !self.recovered && file(&root.join("master.key"))?.is_some() {
                return Err(Error::Locked);
            }
            let raw = Zeroizing::new(random::<16>()?);
            let stored = Zeroizing::new(STANDARD.encode(raw.as_slice()));
            let keychain = match explicit {
                Some(keychain) => keychain.clone(),
                None => SecKeychain::default().map_err(|_| Error::Locked)?,
            };
            match keychain.add_generic_password(&self.service, &self.account, stored.as_bytes()) {
                Ok(()) => {}
                Err(e) if e.code() == errSecDuplicateItem => {}
                Err(_) => return Err(Error::Locked),
            }
            lookup().map_err(|_| Error::Locked)
        }
    }
    impl Keychain for MacKeychain {
        fn encrypt_string(&self, value: &str) -> Result<Vec<u8>> {
            encrypt(&self.password(true)?, value)
        }
        fn decrypt_string(&self, bytes: &[u8]) -> Result<String> {
            decrypt(&self.password(false)?, bytes)
        }
    }
}
#[cfg(target_os = "macos")]
pub use native::MacKeychain;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_envelope_matches_independent_node_crypto_vector() -> Result<()> {
        // Computed with node:crypto pbkdf2Sync and createCipheriv on synthetic input.
        let expected = STANDARD
            .decode("djEwAas0VQmANQnuMMJStVKgE4oyHr7Nsrrp0iHm5ZyQoFk=")
            .unwrap();
        let password = b"synthetic safe storage";
        let message = "Resona temporary fixture 📎";
        assert_eq!(encrypt(password, message)?, expected);
        assert_eq!(decrypt(password, &expected)?, message);
        assert!(decrypt(password, &expected[3..]).is_err());
        assert!(decrypt(password, &expected[..expected.len() - 1]).is_err());
        assert!(decrypt(b"", &expected).is_err());
        Ok(())
    }
}
