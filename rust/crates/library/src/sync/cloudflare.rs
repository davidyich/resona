use super::{
    Head, Transport, hex,
    http::{Client, Http, blob_sha256, verify_blob},
};
use crate::{Error, Result, crypto::hash};
use serde_json::{Value, json};
use url::Url;

const LIMIT: usize = 16 * 1024 * 1024;
fn revision(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| {
            s.len() == 36
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f' | b'-'))
        })
        .ok_or(Error::InvalidArchive)
}

pub struct Cloudflare {
    origin: String,
    library: String,
    identity: Option<String>,
    pub(super) client: Box<dyn Http>,
}

impl Cloudflare {
    pub fn while_active(mut self, lifetime: std::sync::Weak<()>) -> Self {
        self.client = Box::new(super::http::Active(lifetime, self.client));
        self
    }

    pub fn valid_endpoint(endpoint: &str, library: &str) -> bool {
        Self::origin(endpoint, library).is_ok()
    }

    fn origin(endpoint: &str, library: &str) -> Result<String> {
        let url = Url::parse(endpoint.trim()).map_err(|_| Error::Connection)?;
        let library = library.trim();
        if url.scheme() != "https"
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || library.is_empty()
            || library.len() > 64
            || !library.as_bytes()[0].is_ascii_alphanumeric()
            || !library
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::Connection);
        }
        Ok(url.origin().ascii_serialization())
    }
    pub fn new(endpoint: &str, library: &str, token: &str) -> Result<Self> {
        Ok(Self {
            origin: Self::origin(endpoint, library)?,
            library: library.trim().into(),
            identity: None,
            client: Box::new(Client::new(token, false)?),
        })
    }

    fn request(&self, path: &str, method: &str, data: &[u8]) -> Result<Vec<u8>> {
        self.client.request(
            method,
            &format!("{}/v1/libraries/{}{}", self.origin, self.library, path),
            data,
            LIMIT as u64,
        )
    }

    fn metadata(&mut self) -> Result<Option<Head>> {
        let data: Value = serde_json::from_slice(&self.request("", "GET", &[])?)?;
        let identity = data["identity"].as_str().ok_or(Error::InvalidArchive)?;
        if data["protocol"] != 1
            || !hex(identity, 64)
            || self.identity.as_ref().is_some_and(|s| s != identity)
        {
            return Err(Error::InvalidArchive);
        }
        let head = data.get("head").ok_or(Error::InvalidArchive)?;
        let result = if head.is_null() {
            None
        } else {
            let commit = revision(&head["commit"])?;
            let manifest = head["manifest"]
                .as_str()
                .filter(|s| hex(s, 64))
                .ok_or(Error::InvalidArchive)?;
            Some(Head {
                commit: commit.into(),
                tree: String::new(),
                manifest: Some(manifest.into()),
            })
        };
        self.identity = Some(identity.into());
        Ok(result)
    }
}

impl Transport for Cloudflare {
    fn verify_connection(&mut self) -> Result<String> {
        self.metadata()?;
        Ok(format!(
            "cloudflare:{}",
            hash(json!([self.origin, self.library, self.identity]).to_string())
        ))
    }
    fn head(&mut self, initialize: bool) -> Result<Option<Head>> {
        Ok(self.metadata()?.or_else(|| {
            initialize.then(|| Head {
                commit: "0".into(),
                tree: String::new(),
                manifest: None,
            })
        }))
    }
    fn read_blob(&mut self, id: &str) -> Result<Vec<u8>> {
        if !hex(id, 64) {
            return Err(Error::InvalidArchive);
        }
        let bytes = self.request(&format!("/objects/{id}"), "GET", &[])?;
        verify_blob(id, &bytes)?;
        Ok(bytes)
    }
    fn write_blob(&mut self, bytes: &[u8]) -> Result<String> {
        if bytes.len() > LIMIT {
            return Err(Error::InvalidArchive);
        }
        let id = blob_sha256(bytes);
        self.request(&format!("/objects/{id}"), "PUT", bytes)?;
        Ok(id)
    }
    fn publish(&mut self, head: &Head, manifest: &str, objects: &[String]) -> Result<bool> {
        if objects.len() > 10_000 || !hex(manifest, 64) || objects.iter().any(|id| !hex(id, 64)) {
            return Err(Error::InvalidArchive);
        }
        let body = serde_json::to_vec(
            &json!({"expected":head.commit,"manifest":manifest,"objects":objects}),
        )?;
        if body.len() > 1024 * 1024 {
            return Err(Error::InvalidArchive);
        }
        let response = match self.request("/head", "PUT", &body) {
            Err(Error::Http(409)) => return Ok(false),
            result => result?,
        };
        let saved: Value = serde_json::from_slice(&response)?;
        revision(&saved["revision"])?;
        Ok(true)
    }
}
