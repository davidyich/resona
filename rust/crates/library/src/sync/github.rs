use super::{
    Head, Transport, hex,
    http::{Client, Http, sha, verify_blob},
};
use crate::{Error, Result, entry::MAX_SAFE};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

const LIMIT: usize = 100 * 1024 * 1024;
const MANIFEST: &str = ".resona-sync-v1";

pub fn repository(name: &str) -> Result<String> {
    let lower = name.trim().to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    let mut repo = path.strip_suffix('/').unwrap_or(path);
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
        "www.github.com/",
        "github.com/",
        "git@github.com:",
    ] {
        if let Some(value) = repo.strip_prefix(prefix) {
            repo = value;
            break;
        }
    }
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let (owner, project) = repo.split_once('/').ok_or(Error::Connection)?;
    if owner.len() > 39
        || !owner
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || project.len() > 100
        || matches!(project, "" | "." | "..")
        || !project
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_'))
    {
        return Err(Error::Connection);
    }
    Ok(repo.to_string())
}

fn branch_path(value: &str) -> Result<String> {
    if value.split('/').any(|p| matches!(p, "" | ".." | ".")) {
        return Err(Error::InvalidArchive);
    }
    Ok(value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-_.!~*'()".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect())
}

pub struct GitHub {
    origin: String,
    pub(super) client: Box<dyn Http>,
    identity: Option<(i64, String)>,
}

impl GitHub {
    pub fn while_active(mut self, lifetime: std::sync::Weak<()>) -> Self {
        self.client = Box::new(super::http::Active(lifetime, self.client));
        self
    }

    pub fn new(repo: &str, token: &str) -> Result<Self> {
        Ok(Self {
            origin: format!("https://api.github.com/repos/{}", repository(repo)?),
            client: Box::new(Client::new(token, true)?),
            identity: None,
        })
    }

    fn request(&self, method: &str, path: &str, data: Option<Value>) -> Result<Value> {
        let bytes = data
            .as_ref()
            .map(serde_json::to_vec)
            .transpose()?
            .unwrap_or_default();
        let body = self.client.request(
            method,
            &format!("{}{path}", self.origin),
            &bytes,
            2 * LIMIT as u64,
        )?;
        Ok(serde_json::from_slice(&body)?)
    }

    fn get(&self, path: &str) -> Result<Value> {
        self.request("GET", path, None)
    }

    fn write(&mut self, method: &str, path: &str, data: Value) -> Result<Value> {
        self.verify_connection()?;
        self.request(method, path, Some(data))
    }

    fn get_ref(&mut self, branch: &str, initialize: bool) -> Result<Option<Value>> {
        let path = format!("/git/ref/heads/{branch}");
        match self.get(&path) {
            Err(Error::Http(404 | 409)) => {
                let branches = self.get("/branches?per_page=1")?;
                if branches.as_array().ok_or(Error::InvalidArchive)?.is_empty() {
                    if !initialize {
                        return Ok(None);
                    }
                    let init = json!({"message":"Initialize Resona sync","content":STANDARD.encode("Resona sync\n")});
                    match self.write("PUT", "/contents/.resona-sync-init", init) {
                        Err(Error::Http(409 | 422)) | Ok(_) => {}
                        Err(error) => return Err(error),
                    }
                }
                self.get(&path).map(Some)
            }
            result => result.map(Some),
        }
    }

    fn branch(&self) -> Result<String> {
        self.identity
            .as_ref()
            .map(|(_, b)| b.clone())
            .ok_or(Error::Connection)
    }
}

impl Transport for GitHub {
    fn verify_connection(&mut self) -> Result<String> {
        let repo = self.get("")?;
        if repo["private"] != true || repo["visibility"] != "private" {
            return Err(Error::NotPrivate);
        }
        let id = repo["id"]
            .as_i64()
            .filter(|n| (1..=MAX_SAFE).contains(n))
            .ok_or(Error::InvalidArchive)?;
        let branch = branch_path(
            repo["default_branch"]
                .as_str()
                .ok_or(Error::InvalidArchive)?,
        )?;
        if self
            .identity
            .as_ref()
            .is_some_and(|(i, b)| *i != id || *b != branch)
        {
            return Err(Error::Changed);
        }
        self.identity = Some((id, branch));
        Ok(id.to_string())
    }

    fn head(&mut self, initialize: bool) -> Result<Option<Head>> {
        let Some(reference) = self.get_ref(&self.branch()?, initialize)? else {
            return Ok(None);
        };
        let commit = sha(&reference["object"]["sha"])?;
        let details = self.get(&format!("/git/commits/{commit}"))?;
        let tree = sha(&details["tree"]["sha"])?;
        let response = self.get(&format!("/git/trees/{tree}"))?;
        if response["truncated"] != false {
            return Err(Error::InvalidArchive);
        }
        let manifest = if let Some(file) = response["tree"]
            .as_array()
            .ok_or(Error::InvalidArchive)?
            .iter()
            .find(|f| f["path"] == MANIFEST)
        {
            if file["type"] != "blob" {
                return Err(Error::InvalidArchive);
            }
            Some(sha(&file["sha"])?.to_string())
        } else {
            None
        };
        Ok(Some(Head {
            commit: commit.into(),
            tree: tree.into(),
            manifest,
        }))
    }

    fn read_blob(&mut self, id: &str) -> Result<Vec<u8>> {
        if !(hex(id, 40) || hex(id, 64)) {
            return Err(Error::InvalidArchive);
        }
        let result = self.get(&format!("/git/blobs/{id}"))?;
        let size = result["size"].as_u64().ok_or(Error::InvalidArchive)?;
        if result["encoding"] != "base64" || size > LIMIT as u64 {
            return Err(Error::InvalidArchive);
        }
        let encoded = result["content"]
            .as_str()
            .ok_or(Error::InvalidArchive)?
            .replace(['\r', '\n'], "");
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| Error::InvalidArchive)?;
        if size != bytes.len() as u64 {
            return Err(Error::InvalidArchive);
        }
        verify_blob(id, &bytes)?;
        Ok(bytes)
    }

    fn write_blob(&mut self, bytes: &[u8]) -> Result<String> {
        if bytes.len() > LIMIT {
            return Err(Error::InvalidArchive);
        }
        let result = self.write(
            "POST",
            "/git/blobs",
            json!({"encoding":"base64","content":STANDARD.encode(bytes)}),
        )?;
        let id = sha(&result["sha"])?;
        verify_blob(id, bytes)?;
        Ok(id.into())
    }

    fn publish(&mut self, head: &Head, manifest: &str, objects: &[String]) -> Result<bool> {
        let mut files = vec![json!({"path":MANIFEST,"mode":"100644","type":"blob","sha":manifest})];
        files.extend(objects.iter().map(|id|json!({"path":format!(".resona-sync-objects/{id}"),"mode":"100644","type":"blob","sha":id})));
        let tree = self.write(
            "POST",
            "/git/trees",
            json!({"base_tree":head.tree,"tree":files}),
        )?;
        let tree_id = sha(&tree["sha"])?;
        let commit = self.write(
            "POST",
            "/git/commits",
            json!({"message":"Synchronize Resona library","tree":tree_id,"parents":[head.commit]}),
        )?;
        let commit_id = sha(&commit["sha"])?;
        let path = format!("/git/refs/heads/{}", self.branch()?);
        match self.write("PATCH", &path, json!({"sha":commit_id,"force":false})) {
            Ok(_) => Ok(true),
            Err(error @ Error::Http(409 | 422)) => {
                if self.head(false)?.is_some_and(|h| h.commit == head.commit) {
                    Err(error)
                } else {
                    Ok(false)
                }
            }
            Err(error) => Err(error),
        }
    }
}
