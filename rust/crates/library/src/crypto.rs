//! Formats from desktop/library-storage.ts and sync/crypto.ts.
//! Local boxes authenticate the logical path and put the tag before ciphertext.
//! Sync envelopes authenticate both the wire header and the payload kind.

use crate::{Error, Result};
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce, Tag,
    aead::{Aead, AeadInPlace, Payload},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub(crate) type Key = Zeroizing<[u8; 32]>;
pub(crate) fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

pub(crate) fn seal(key: &[u8; 32], name: &str, raw: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<12>()?;
    let mut out = Vec::with_capacity(raw.len() + 28);
    out.extend_from_slice(&nonce);
    out.resize(28, 0);
    out.extend_from_slice(raw);
    let tag = Aes256Gcm::new(key.into())
        .encrypt_in_place_detached(
            Nonce::from_slice(&nonce),
            format!("resona/1/{name}").as_bytes(),
            &mut out[28..],
        )
        .map_err(|_| Error::Authentication)?;
    out[12..28].copy_from_slice(&tag);
    Ok(out)
}

pub(crate) fn unseal(key: &[u8; 32], name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() < 28 {
        return Err(Error::Authentication);
    }
    let mut raw = bytes[28..].to_vec();
    Aes256Gcm::new(key.into())
        .decrypt_in_place_detached(
            Nonce::from_slice(&bytes[..12]),
            format!("resona/1/{name}").as_bytes(),
            &mut raw,
            Tag::from_slice(&bytes[12..28]),
        )
        .map_err(|_| Error::Authentication)?;
    Ok(raw)
}

const MARKER: &[u8] = b"ResonaSync1\0";
const SALT_END: usize = MARKER.len() + 16;
const HEADER: usize = SALT_END + 12;

#[derive(Clone, Copy)]
pub enum Kind {
    Manifest,
    Audio,
    LocalRecovery,
}

impl Kind {
    fn aad(self, header: &[u8]) -> Vec<u8> {
        let kind: &[u8] = match self {
            Self::Manifest => b"manifest",
            Self::Audio => b"audio",
            Self::LocalRecovery => b"local-recovery",
        };
        [header, kind].concat()
    }
}

pub struct Envelope(Option<([u8; 16], Key)>);

impl Envelope {
    pub fn is_encrypted(bytes: &[u8]) -> bool {
        bytes.starts_with(MARKER)
    }

    pub fn open(encrypted: bool, password: &str, existing: Option<&[u8]>) -> Result<Self> {
        if existing.is_some_and(|v| Self::is_encrypted(v) != encrypted) {
            return Err(Error::EncryptionMismatch);
        }
        if !encrypted {
            return Ok(Self(None));
        }
        if password.trim().is_empty() {
            return Err(Error::Authentication);
        }
        let salt = match existing {
            Some(data) if data.len() >= HEADER + 16 => {
                data[MARKER.len()..SALT_END].try_into().unwrap()
            }
            Some(_) => return Err(Error::Authentication),
            None => random::<16>()?,
        };
        let mut key = Key::default();
        let params = scrypt::Params::new(17, 8, 1, 32).map_err(|_| Error::Authentication)?;
        scrypt::scrypt(password.as_bytes(), &salt, &params, key.as_mut())
            .map_err(|_| Error::Authentication)?;
        Ok(Self(Some((salt, key))))
    }

    pub fn pack(&self, bytes: &[u8], kind: Kind) -> Result<Vec<u8>> {
        let Some((salt, key)) = &self.0 else {
            return Ok(bytes.to_vec());
        };
        let nonce = random::<12>()?;
        let mut out = Vec::with_capacity(HEADER + bytes.len() + 16);
        out.extend_from_slice(MARKER);
        out.extend_from_slice(salt);
        out.extend_from_slice(&nonce);
        let aad = kind.aad(&out);
        out.extend_from_slice(bytes);
        let tag = Aes256Gcm::new((&**key).into())
            .encrypt_in_place_detached(Nonce::from_slice(&nonce), &aad, &mut out[HEADER..])
            .map_err(|_| Error::Authentication)?;
        out.extend_from_slice(&tag);
        Ok(out)
    }

    pub fn unpack(&self, bytes: &[u8], kind: Kind) -> Result<Vec<u8>> {
        let Some((salt, key)) = &self.0 else {
            return Ok(bytes.to_vec());
        };
        if bytes.len() < HEADER + 16
            || !Self::is_encrypted(bytes)
            || &bytes[MARKER.len()..SALT_END] != salt
        {
            return Err(Error::Authentication);
        }
        Aes256Gcm::new((&**key).into())
            .decrypt(
                Nonce::from_slice(&bytes[SALT_END..HEADER]),
                Payload {
                    msg: &bytes[HEADER..],
                    aad: &kind.aad(&bytes[..HEADER]),
                },
            )
            .map_err(|_| Error::Authentication)
    }
}

pub(crate) fn direct_key(password: &str) -> Option<Key> {
    let mut key = Key::default();
    (URL_SAFE_NO_PAD.decode_slice(password, key.as_mut()).ok()? == 32).then_some(key)
}

pub(crate) fn recover_key(password: &str, data: &[u8]) -> Result<Key> {
    if password.trim().is_empty() || password.encode_utf16().count() > 4096 || data.len() > 32768 {
        return Err(Error::Authentication);
    }
    let record: Value = serde_json::from_slice(data).map_err(|_| Error::Authentication)?;
    if record["version"] != 1 || !record["copy"].is_string() {
        return Err(Error::Authentication);
    }
    let wrapped = STANDARD
        .decode(record["wrapped"].as_str().ok_or(Error::Authentication)?)
        .map_err(|_| Error::Authentication)?;
    let envelope = Envelope::open(true, password, Some(&wrapped))?;
    let bytes = Zeroizing::new(envelope.unpack(&wrapped, Kind::LocalRecovery)?);
    Ok(Key::new(
        bytes
            .as_slice()
            .try_into()
            .map_err(|_| Error::Authentication)?,
    ))
}

pub(crate) fn shared_password(record: &[u8], key: &Key) -> Result<Zeroizing<String>> {
    let data: Value = serde_json::from_slice(record)?;
    if data["version"] != 1 {
        return Err(Error::Authentication);
    }
    let decode = |field: &str| {
        STANDARD
            .decode(data[field].as_str().ok_or(Error::Authentication)?)
            .map_err(|_| Error::Authentication)
    };
    let context = format!("recovery/1/{}", hash(decode("wrapped")?));
    let raw = unseal(key, &context, &decode("copy")?)?;
    Ok(Zeroizing::new(
        String::from_utf8(raw).map_err(|_| Error::Authentication)?,
    ))
}

pub(crate) fn wrap_key(password: &str, key: &[u8; 32]) -> Result<Vec<u8>> {
    if password.trim().is_empty() || password.encode_utf16().count() > 4096 {
        return Err(Error::Authentication);
    }
    let envelope = Envelope::open(true, password, None)?;
    let wrapped = envelope.pack(key, Kind::LocalRecovery)?;
    let context = format!("recovery/1/{}", hash(&wrapped));
    let copy = seal(key, &context, password.as_bytes())?;
    if *Zeroizing::new(envelope.unpack(&wrapped, Kind::LocalRecovery)?) != key
        || *Zeroizing::new(unseal(key, &context, &copy)?) != password.as_bytes()
    {
        return Err(Error::Authentication);
    }
    Ok(serde_json::to_vec(
        &json!({"version":1,"wrapped":STANDARD.encode(wrapped),"copy":STANDARD.encode(copy)}),
    )?)
}
