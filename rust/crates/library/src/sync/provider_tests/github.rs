use super::{Error, GitHub, Http, Mutex, Result};
use crate::{
    Entry, Library,
    sync::{Mode, Options, check_connection, synchronize},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

const SHA: &str = "97d606f9484d958c6a9ec14bc5f86fc9d65832d6";
const ORIGIN: &str = "https://api.github.com/repos/fixture/test";
const MANIFEST: &str = ".resona-sync-v1";
#[derive(Default)]
struct Repository {
    head: Option<String>,
    staged: BTreeMap<String, Value>,
    tree: BTreeMap<String, Value>,
    writes: usize,
    blobs: HashMap<String, Vec<u8>>,
    cancel_after_staging: Option<Arc<()>>,
}
#[derive(Clone, Default)]
struct LocalGit(Arc<Mutex<Repository>>);
impl LocalGit {
    fn connect(&self) -> Result<GitHub> {
        let mut github = GitHub::new("Fixture/Test", "SYNTHETIC_GITHUB_TOKEN")?;
        github.client = Box::new(self.clone());
        Ok(github)
    }
}
impl Http for LocalGit {
    fn request(&self, method: &str, url: &str, body: &[u8], _: u64) -> Result<Vec<u8>> {
        let path = url.strip_prefix(ORIGIN).unwrap();
        let mut state = self.0.lock().unwrap();
        let data = if method != "GET" {
            state.writes += 1;
            serde_json::from_slice::<Value>(body)?
        } else {
            Value::Null
        };
        let response = match (method, path) {
            ("GET", "") => {
                json!({"id":8,"private":true,"visibility":"private","default_branch":"main"})
            }
            ("GET", "/git/ref/heads/main") => {
                let commit = state.head.as_ref().ok_or(Error::Http(409))?;
                json!({"object":{"sha":commit}})
            }
            ("GET", "/branches?per_page=1") => json!([]),
            ("PUT", "/contents/.resona-sync-init") => {
                assert!(state.head.is_none());
                state.head = Some(SHA.into());
                json!({})
            }
            ("GET", path) if path.starts_with("/git/commits/") => {
                assert_eq!(path.strip_prefix("/git/commits/"), state.head.as_deref());
                json!({"tree":{"sha":SHA}})
            }
            ("GET", path) if path.starts_with("/git/trees/") => {
                assert_eq!(path.strip_prefix("/git/trees/"), Some(SHA));
                json!({"truncated":false,"tree":state.tree.values().collect::<Vec<_>>()})
            }
            ("GET", path) if path.starts_with("/git/blobs/") => {
                let id = path.strip_prefix("/git/blobs/").unwrap();
                let blob = &state.blobs[id];
                json!({"encoding":"base64","size":blob.len(),"content":STANDARD.encode(blob)})
            }
            ("POST", "/git/blobs") => {
                assert_eq!(data["encoding"], "base64");
                let bytes = STANDARD.decode(data["content"].as_str().unwrap()).unwrap();
                let sha = format!(
                    "{:x}",
                    Sha1::new()
                        .chain_update(format!("blob {}\0", bytes.len()))
                        .chain_update(&bytes)
                        .finalize()
                );
                state.blobs.insert(sha.clone(), bytes);
                json!({"sha":sha})
            }
            ("POST", "/git/trees") => {
                assert_eq!(data["base_tree"], SHA);
                assert_eq!(data["tree"][0]["path"], MANIFEST);
                let mut staged = BTreeMap::new();
                for file in data["tree"].as_array().unwrap() {
                    let path = file["path"].as_str().unwrap();
                    let sha = file["sha"].as_str().unwrap();
                    assert_eq!(file["type"], "blob");
                    assert!(
                        path == MANIFEST || path.strip_prefix(".resona-sync-objects/") == Some(sha)
                    );
                    assert!(state.blobs.contains_key(sha));
                    staged.insert(path.to_owned(), file.clone());
                }
                state.staged = staged;
                state.cancel_after_staging = None;
                json!({"sha":SHA})
            }
            ("POST", "/git/commits") => {
                assert_eq!(data["parents"][0], state.head.as_deref().unwrap());
                assert_eq!(data["tree"], SHA);
                json!({"sha":format!("{:040x}", state.writes)})
            }
            ("PATCH", "/git/refs/heads/main") => {
                assert_eq!(data["force"], false);
                state.head = Some(data["sha"].as_str().unwrap().into());
                let staged = std::mem::take(&mut state.staged);
                state.tree.extend(staged);
                json!({})
            }
            _ => panic!("unexpected request {method} {path}"),
        };
        Ok(serde_json::to_vec(&response)?)
    }
}
#[test]
fn github_cancellation_stops_before_publishing_and_setup_can_resume() -> Result<()> {
    let (a, b) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut e = Entry::new("note", "A fresh archive");
    e.status = "ready".into();
    let id = e.id.clone();
    left.put(e)?;
    let server = LocalGit::default();
    let mut github = server.connect()?;
    let opts = |mode| Options {
        mode,
        audio: false,
        encrypted: false,
        passphrase: "",
    };
    assert!(!check_connection(&mut github, opts(Mode::New))?);
    assert_eq!(server.0.lock().unwrap().writes, 0);
    let active = Arc::new(());
    let mut cancelled = server.connect()?.while_active(Arc::downgrade(&active));
    server.0.lock().unwrap().cancel_after_staging = Some(active);
    assert!(matches!(
        synchronize(&mut left, &mut cancelled, opts(Mode::New)),
        Err(Error::Changed)
    ));
    assert!(!server.0.lock().unwrap().tree.contains_key(MANIFEST));
    assert!(matches!(
        synchronize(&mut right, &mut github, opts(Mode::Existing)),
        Err(Error::Changed)
    ));
    assert_eq!(
        synchronize(&mut left, &mut github, opts(Mode::New))?.pushed,
        1
    );
    let writes = server.0.lock().unwrap().writes;
    assert!(check_connection(&mut github, opts(Mode::Existing))?);
    assert!(matches!(
        synchronize(&mut right, &mut github, opts(Mode::New)),
        Err(Error::Changed)
    ));
    assert_eq!(
        synchronize(&mut right, &mut github, opts(Mode::Existing))?.pulled,
        1
    );
    assert_eq!(right.get(&id).unwrap().title, "A fresh archive");
    assert_eq!(server.0.lock().unwrap().writes, writes);
    Ok(())
}

#[test]
#[ignore = "Runs the Electron 0.2.5 synchronizer with Node and tsx"]
fn github_electron_025_roundtrip_plain_and_encrypted() -> Result<()> {
    for case in super::roundtrip::CASES {
        let server = LocalGit::default();
        let network = super::roundtrip::Network::default();
        let mut github = server.connect()?;
        github.client = network.wrap(server.clone());
        super::roundtrip::check(
            "github",
            &server,
            github,
            &network,
            || server.0.lock().unwrap().writes,
            case,
        )?;
    }
    Ok(())
}

#[test]
fn github_live_draft_is_local_until_completion_while_other_entries_converge() -> Result<()> {
    use crate::sync::SyncSnapshot;
    let (a, b) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let mut here = Library::open_writable(a.path())?;
    let mut other = Library::open_writable(b.path())?;
    let git = LocalGit::default();
    let mut github = git.connect()?;
    let opts = || Options {
        mode: Mode::Normal,
        encrypted: false,
        passphrase: "",
        audio: true,
    };
    let mut ready = Entry::new("note", "from device B");
    ready.status = "ready".into();
    let remote = ready.id.clone();
    other.put(ready)?;
    synchronize(&mut other, &mut github, opts())?;
    let mut outgoing = Entry::new("note", "from device A");
    outgoing.status = "ready".into();
    let local = outgoing.id.clone();
    here.put(outgoing)?;
    let snapshot = SyncSnapshot::capture(&here)?;
    let meeting = Entry::new("meeting", "unpublished meeting");
    let id = meeting.id.clone();
    here.put(meeting)?;
    let pending = snapshot.transfer(&mut github, opts())?;
    here.update(&id, json!({"recordingNotes":"unpublished notes"}))?;
    here.write_audio(&id, "mic-000000.flac", b"unpublished media")?;
    // A concurrent dictation can finish and be transcribed before GitHub replies.
    let voice = Entry::new("dictation", "dictation");
    let voice_id = voice.id.clone();
    here.put(voice)?;
    for status in ["pending", "processing", "ready"] {
        here.update(&voice_id, json!({"status":status}))?;
    }
    let report = pending.commit(&mut here)?;
    assert_eq!((report.pushed, report.pulled), (1, 1));
    assert_eq!(here.get(&remote).unwrap().title, "from device B");
    synchronize(&mut other, &mut github, opts())?;
    assert!(other.get(&voice_id).is_none());
    assert_eq!(synchronize(&mut here, &mut github, opts())?.pushed, 1);
    let writes = git.0.lock().unwrap().writes;
    synchronize(&mut other, &mut github, opts())?;
    assert_eq!(other.get(&voice_id).unwrap().status, "ready");
    assert!(other.get(&local).is_some() && other.get(&id).is_none());
    assert_eq!(synchronize(&mut here, &mut github, opts())?.pushed, 0);
    {
        let saved = git.0.lock().unwrap();
        assert_eq!(saved.writes, writes);
        assert!(
            saved
                .blobs
                .values()
                .all(|data| !String::from_utf8_lossy(data).contains("unpublished"))
        );
    }
    here.update(&id, json!({"status":"pending"}))?;
    assert_eq!(synchronize(&mut here, &mut github, opts())?.pushed, 1);
    assert_eq!(synchronize(&mut other, &mut github, opts())?.pulled, 1);
    assert_eq!(
        other.get(&id).unwrap().recording_notes.as_deref(),
        Some("unpublished notes")
    );
    assert_eq!(
        other.read_audio(&id, "mic-000000.flac")?,
        b"unpublished media"
    );
    Ok(())
}
