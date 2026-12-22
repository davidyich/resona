//! ResonaSync1 wire format shared by GitHub and Cloudflare.
//! Revision hashes follow JSON.stringify, including integer-like property names,
//! UTF-16 ordering for other keys and ECMAScript number formatting.

use serde::{Deserialize, Serialize};
mod cloudflare;
mod engine;
mod github;
mod http;
#[cfg(test)]
mod provider_tests;
pub use cloudflare::Cloudflare;
pub use github::{GitHub, repository};
pub use http::verify_blob;
mod merge;
mod settings;
pub use engine::{
    Head, Mode, Options, PendingSync, Report, SyncSnapshot, Transport, check_connection,
    synchronize,
};
use serde_json::Value;
pub use settings::{portable_settings, sanitize_settings};
use std::{cmp::Ordering, collections::HashSet};

use crate::{
    Error, Result,
    crypto::{Envelope, Kind, hash},
    entry::{MAX_SAFE, audio_name, uuid},
};

pub(crate) fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

fn index(key: &str) -> Option<u32> {
    let n = key.parse::<u32>().ok()?;
    (n != u32::MAX && n.to_string() == key).then_some(n)
}

fn compare(a: &str, b: &str) -> Ordering {
    match (index(a), index(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => a.encode_utf16().cmp(b.encode_utf16()),
    }
}

fn write_json(v: &Value, out: &mut String) {
    match v {
        Value::Object(map) => {
            out.push('{');
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort_unstable_by(|a, b| compare(a, b));
            for (i, key) in keys.into_iter().enumerate() {
                if i != 0 {
                    out.push(',')
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                write_json(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(values) => {
            out.push('[');
            for (i, child) in values.iter().enumerate() {
                if i != 0 {
                    out.push(',')
                }
                write_json(child, out);
            }
            out.push(']');
        }
        Value::Number(n) => out.push_str(ryu_js::Buffer::new().format_finite(n.as_f64().unwrap())),
        _ => out.push_str(&v.to_string()),
    }
}

pub fn canonical(v: &Value) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

pub fn revision(v: &Value) -> String {
    hash(canonical(v))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Audio(pub String, pub String, pub String);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: u32,
    pub items: Vec<(Value, Vec<Audio>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_archive: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
}

fn timestamp(t: &Value) -> bool {
    t.as_i64()
        .is_some_and(|t| (-MAX_SAFE..=MAX_SAFE).contains(&t))
}

impl Manifest {
    pub fn decode(bytes: &[u8], envelope: &Envelope) -> Result<Self> {
        let data = envelope.unpack(bytes, Kind::Manifest)?;
        let value: Value = serde_json::from_slice(&data)?;
        if value.get("settings").is_some_and(|v| !v.is_object()) {
            return Err(Error::InvalidArchive);
        }
        let manifest: Self = serde_json::from_value(value)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn encode(&self, envelope: &Envelope) -> Result<Vec<u8>> {
        self.validate()?;
        let data = canonical(&serde_json::to_value(self)?);
        envelope.pack(data.as_bytes(), Kind::Manifest)
    }

    pub fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        if self.version != 1 || self.settings.as_ref().is_some_and(|s| !s.is_object()) {
            return Err(Error::InvalidArchive);
        }
        for (item, files) in &self.items {
            let id = item["id"].as_str().ok_or(Error::InvalidArchive)?;
            if !uuid(id)
                || !timestamp(&item["updatedAt"])
                || item.get("deleted").is_some_and(|v| !v.is_boolean())
                || !ids.insert(id)
            {
                return Err(Error::InvalidArchive);
            }
            let mut names = HashSet::new();
            for Audio(name, digest, sha) in files {
                if !audio_name(name)
                    || !hex(digest, 64)
                    || !(hex(sha, 40) || hex(sha, 64))
                    || !names.insert(name)
                {
                    return Err(Error::InvalidArchive);
                }
            }
        }
        for o in &self.object_archive {
            if !o["entryId"].as_str().is_some_and(uuid)
                || !timestamp(&o["deletedAt"])
                || !o["object"]["id"].as_str().is_some_and(|id| !id.is_empty())
            {
                return Err(Error::InvalidArchive);
            }
        }
        Ok(())
    }

    pub fn read_audio(
        &self,
        envelope: &Envelope,
        id: &str,
        name: &str,
        read: impl FnOnce(&str) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let Audio(_, digest, sha) = self
            .items
            .iter()
            .find(|(e, _)| e["id"] == id)
            .and_then(|(_, files)| files.iter().find(|f| f.0 == name))
            .ok_or(Error::NotFound)?;
        let raw = envelope.unpack(&read(sha)?, Kind::Audio)?;
        if raw.len() > 6 * 1024 * 1024 || hash(&raw) != *digest {
            return Err(Error::InvalidArchive);
        }
        Ok(raw)
    }
}
