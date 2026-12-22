use super::{
    Cloudflare, GitHub, Transport,
    http::{Http, blob_sha256},
};
use crate::{Error, Result, crypto::hash};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Mutex;

mod github;
mod roundtrip;
mod worker;

struct Exchange {
    method: &'static str,
    path: String,
    body: Option<Value>,
    response: Result<Vec<u8>>,
}

impl Exchange {
    fn get(path: &str, body: Value) -> Self {
        Self {
            method: "GET",
            path: path.into(),
            body: None,
            response: Ok(body.to_string().into_bytes()),
        }
    }
    fn post(method: &'static str, path: &str, body: Value, result: Result<Value>) -> Self {
        Self {
            method,
            path: path.into(),
            body: Some(body),
            response: result.map(|v| v.to_string().into_bytes()),
        }
    }
}

struct Script {
    base: &'static str,
    calls: Mutex<VecDeque<Exchange>>,
}

impl Script {
    fn new(base: &'static str, steps: Vec<Exchange>) -> Self {
        Self {
            base,
            calls: Mutex::new(steps.into()),
        }
    }
}
impl Http for Script {
    fn request(&self, method: &str, url: &str, body: &[u8], _: u64) -> Result<Vec<u8>> {
        let call = self
            .calls
            .lock()
            .unwrap()
            .pop_front()
            .expect("unplanned request");
        assert_eq!(method, call.method);
        assert_eq!(url, format!("{}{}", self.base, call.path));
        if let Some(expected) = call.body {
            assert_eq!(serde_json::from_slice::<Value>(body)?, expected)
        } else {
            assert!(body.is_empty())
        }
        call.response
    }
}
impl Drop for Script {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.calls.get_mut().unwrap().is_empty())
        }
    }
}

#[test]
fn github_rechecks_privacy_before_write_and_verifies_git_sha1() -> Result<()> {
    let mut github = GitHub::new(
        "https://GitHub.com/Owner/Project.GIT?tab=overview",
        "example",
    )?;
    let repo = || {
        Exchange::get(
            "",
            json!({"id":4,"private":true,"visibility":"private","default_branch":"main/eu"}),
        )
    };
    let sha = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
    github.client = Box::new(Script::new(
        "https://api.github.com/repos/owner/project",
        vec![
            repo(),
            Exchange::get("/git/ref/heads/main/eu", json!({"object":{"sha":sha}})),
            Exchange::get(&format!("/git/commits/{sha}"), json!({"tree":{"sha":sha}})),
            Exchange::get(
                &format!("/git/trees/{sha}"),
                json!({"truncated":false,"tree":[]}),
            ),
            repo(),
            Exchange::post(
                "POST",
                "/git/blobs",
                json!({"encoding":"base64","content":""}),
                Ok(json!({"sha":sha})),
            ),
            Exchange::get(
                &format!("/git/blobs/{sha}"),
                json!({"encoding":"base64","content":"YQ==","size":1}),
            ),
            Exchange::get(
                "",
                json!({"id":4,"private":false,"visibility":"public","default_branch":"main/eu"}),
            ),
        ],
    ));
    assert_eq!(github.verify_connection()?, "4");
    assert_eq!(github.head(false)?.unwrap().commit, sha);
    assert_eq!(github.write_blob(&[])?, sha);
    assert!(matches!(github.read_blob(sha), Err(Error::InvalidArchive)));
    assert!(matches!(
        github.write_blob(b"draft"),
        Err(Error::NotPrivate)
    ));
    Ok(())
}

#[test]
fn cloudflare_publishes_expected_head_and_detects_replaced_library() -> Result<()> {
    let mut cloud = Cloudflare::new("https://WORKER.example/", "demo", "example")?;
    let identity = "d".repeat(64);
    let meta = || Exchange::get("", json!({"protocol":1,"identity":identity,"head":null}));
    let sha = blob_sha256(b"manifest");
    cloud.client = Box::new(Script::new(
        "https://worker.example/v1/libraries/demo",
        vec![
            meta(),
            meta(),
            Exchange {
                method: "GET",
                path: format!("/objects/{sha}"),
                body: None,
                response: Ok(b"manifest".to_vec()),
            },
            Exchange::post(
                "PUT",
                "/head",
                json!({"expected":"0","manifest":sha,"objects":[]}),
                Err(Error::Http(409)),
            ),
            Exchange::get(
                "",
                json!({"protocol":1,"identity":"a".repeat(64),"head":null}),
            ),
        ],
    ));
    let expected = hash(format!(r#"["https://worker.example","demo","{identity}"]"#));
    assert_eq!(cloud.verify_connection()?, format!("cloudflare:{expected}"));
    let head = cloud.head(true)?.unwrap();
    assert_eq!(cloud.read_blob(&sha)?, b"manifest");
    assert!(!cloud.publish(&head, &sha, &[])?);
    assert!(matches!(cloud.head(false), Err(Error::InvalidArchive)));
    Ok(())
}

#[test]
fn invalid_destinations_never_receive_a_request() {
    for s in [
        "https://example.org/a",
        "https://user@example.org",
        "http://example.org",
        "https://example.org?t=x",
    ] {
        assert!(Cloudflare::new(s, "library", "fixture").is_err());
    }
    for s in [
        "owner/..",
        "owner/a/path",
        "https://user@github.com/some/repo",
        "other.example/o/r",
    ] {
        assert!(GitHub::new(s, "fixture").is_err());
    }
}
