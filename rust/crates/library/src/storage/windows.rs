//! Windows adapter for the Resona safeStorage envelope. Access is explicitly
//! bound to a Resona profile and rechecked against its library marker. No
//! system-wide profile lookup, fallback key or automatic key replacement.

use super::{Keychain, KeychainRoot, atomic, file, optional};
use crate::{
    Error, Result,
    crypto::{Key, random},
    library_location, read_marker,
};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

const VERSION: &[u8] = b"v10";
const PREFIX: &[u8] = b"DPAPI";
const STATE_LIMIT: u64 = 16 * 1024 * 1024;

pub struct WindowsKeychain {
    profile: PathBuf,
    binding: KeychainRoot,
    recovered: bool,
}

impl WindowsKeychain {
    pub fn for_profile(profile: &Path) -> Result<Self> {
        let root = library_location(profile, None)?;
        let library_id = read_marker(&root)?;
        Ok(Self {
            profile: profile.to_path_buf(),
            binding: KeychainRoot::Active(library_id),
            recovered: false,
        })
    }

    pub fn for_electron_import(profile: &Path, source: &crate::ImportSource) -> Result<Self> {
        if !source.matches_device_profile(profile)? {
            return Err(Error::Changed);
        }
        Ok(Self {
            profile: profile.to_owned(),
            binding: KeychainRoot::Original(source.clone()),
            recovered: false,
        })
    }

    /// Only a successfully authenticated library may initialize a missing
    /// profile key after migration. Never overwrite an unreadable DPAPI key.
    pub fn remember_unlocked(profile: &Path, library: &mut crate::Library) -> Result<()> {
        let mut safe = Self::for_profile(profile)?;
        if !library.recovered()
            || !library.encrypted()
            || library.root() != library_location(profile, None)?
        {
            return Err(Error::Changed);
        }
        safe.recovered = true;
        library.enable_encryption(&safe, None)
    }

    fn key(&self, create: bool) -> Result<Key> {
        let root = self.binding.verify(&self.profile, create)?;
        let path = self.profile.join("Local State");
        let previous = optional(&path, STATE_LIMIT)?;
        let mut state: Value = match &previous {
            Some(data) => serde_json::from_slice(data).map_err(|_| Error::Locked)?,
            None => json!({}),
        };
        if !state.is_object() || state.get("os_crypt").is_some_and(|v| !v.is_object()) {
            return Err(Error::Locked);
        }
        if let Some(saved) = state["os_crypt"].get("encrypted_key") {
            let raw = STANDARD
                .decode(saved.as_str().ok_or(Error::Locked)?)
                .map_err(|_| Error::Locked)?;
            let wrapped = raw.strip_prefix(PREFIX).ok_or(Error::Locked)?;
            let key = dpapi(wrapped, false)?;
            return Ok(Key::new(
                key.as_slice().try_into().map_err(|_| Error::Locked)?,
            ));
        }
        // Never initialize a different key over a protected library.
        if !create || (!self.recovered && file(&root.join("master.key"))?.is_some()) {
            return Err(Error::Locked);
        }
        let key = Key::new(random::<32>()?);
        let wrapped = dpapi(key.as_slice(), true)?;
        if dpapi(&wrapped, false)?.as_slice() != key.as_slice() {
            return Err(Error::Locked);
        }
        state["os_crypt"]["encrypted_key"] = STANDARD
            .encode([PREFIX, wrapped.as_slice()].concat())
            .into();
        if optional(&path, STATE_LIMIT)? != previous {
            return Err(Error::Changed);
        }
        atomic(&path, &serde_json::to_vec(&state)?, previous.is_some())?;
        Ok(key)
    }
}

impl Keychain for WindowsKeychain {
    fn encrypt_string(&self, value: &str) -> Result<Vec<u8>> {
        let key = self.key(true)?;
        let nonce = random::<12>()?;
        let encrypted = Aes256Gcm::new((&*key).into())
            .encrypt(Nonce::from_slice(&nonce), value.as_bytes())
            .map_err(|_| Error::Locked)?;
        Ok([VERSION, &nonce, &encrypted].concat())
    }

    fn decrypt_string(&self, bytes: &[u8]) -> Result<String> {
        let raw = bytes
            .strip_prefix(VERSION)
            .filter(|v| v.len() >= 28)
            .ok_or(Error::Locked)?;
        let key = self.key(false)?;
        let data = Aes256Gcm::new((&*key).into())
            .decrypt(Nonce::from_slice(&raw[..12]), &raw[12..])
            .map_err(|_| Error::Locked)?;
        String::from_utf8(data).map_err(|_| Error::Locked)
    }
}

fn dpapi(input: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    if input.is_empty() || input.len() > 32768 {
        return Err(Error::Locked);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: Both synchronous Win32 calls borrow the live input blob and
    // initialize the output with an allocation owned by the caller on success.
    // No optional entropy, prompt or machine-wide protection is requested.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(Error::Locked);
    }
    // SAFETY: On success DPAPI returned cbData initialized bytes. No other
    // references to this output exist. Clear it before the required LocalFree.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}
