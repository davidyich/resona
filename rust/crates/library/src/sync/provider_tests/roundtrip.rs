//! The reference client and Rust exercise the same isolated transport. Capture
//! PUT/POST counts as well as head changes so a redundant upload is visible.
use super::{Error, Http, Mutex, Result, Transport};
use crate::{
    Library,
    crypto::Envelope,
    sync::{Audio, Manifest, Mode, Options, Report, synchronize},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Case {
    Plain,
    Encrypted,
    ProtectedLibrary,
}

pub(super) const CASES: [Case; 3] = [Case::Plain, Case::Encrypted, Case::ProtectedLibrary];

enum Disconnect {
    Download(String),
    Published,
}

#[derive(Clone, Default)]
pub(super) struct Network {
    fault: Arc<Mutex<Option<Disconnect>>>,
}

impl Network {
    pub(super) fn wrap(&self, http: impl Http + 'static) -> Box<dyn Http> {
        Box::new(Interruptible {
            network: self.clone(),
            http,
        })
    }

    fn arm(&self, disconnect: Disconnect) {
        assert!(self.fault.lock().unwrap().replace(disconnect).is_none());
    }
}

struct Interruptible<T> {
    network: Network,
    http: T,
}

impl<T: Http> Http for Interruptible<T> {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        let mut fault = self.network.fault.lock().unwrap();
        let reset = || io::Error::from(io::ErrorKind::ConnectionReset).into();
        if matches!(fault.as_ref(), Some(Disconnect::Download(sha)) if method == "GET" && url.ends_with(sha))
        {
            fault.take();
            return Err(reset());
        }
        let response = self.http.request(method, url, body, limit)?;
        if matches!(*fault, Some(Disconnect::Published))
            && ((method == "PATCH" && url.ends_with("/git/refs/heads/main"))
                || (method == "PUT" && url.ends_with("/head")))
        {
            fault.take();
            return Err(reset());
        }
        Ok(response)
    }
}

fn electron_sync(
    provider: &str,
    server: &impl Http,
    root: &Path,
    action: &str,
    case: Case,
) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Request {
        method: String,
        url: String,
        body: String,
    }

    let mut child = Command::new("node")
        .args(["--import", "tsx", "tests/sync/archive-025.mjs"])
        .arg(root)
        .arg(action)
        .arg(provider)
        .arg(match case {
            Case::Plain => "plain",
            Case::Encrypted => "encrypted",
            Case::ProtectedLibrary => "protected",
        })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut responses = child.stdin.take().unwrap();
    let requests = BufReader::new(child.stdout.take().unwrap());
    let served = (|| -> Result<()> {
        for line in requests.lines() {
            let request: Request = serde_json::from_str(&line?)?;
            let bytes = STANDARD
                .decode(request.body)
                .map_err(|_| Error::InvalidArchive)?;
            let (status, body) =
                match server.request(&request.method, &request.url, &bytes, 16 * 1024 * 1024) {
                    Ok(bytes) => (200, STANDARD.encode(bytes)),
                    Err(Error::Http(status)) => (status, String::new()),
                    Err(error) => return Err(error),
                };
            writeln!(responses, "{}", json!({"status":status,"body":body}))?;
            responses.flush()?;
        }
        Ok(())
    })();
    drop(responses);
    let status = child.wait()?;
    served?;
    assert!(
        status.success(),
        "Electron 0.2.5 {action}, {provider} {case:?}: {status}"
    );
    Ok(())
}

pub(super) fn check(
    provider: &str,
    server: &impl Http,
    mut remote: impl Transport,
    network: &Network,
    writes: impl Fn() -> usize,
    case: Case,
) -> Result<()> {
    const PASSWORD: &str = "Synthetic archive password";
    const ID: &str = "01234567-aaaa-4bbb-accc-abcdef012341";
    const MIC: &str = "mic-000001.flac";
    const SYSTEM: &str = "system-000002.flac";
    const LATER: &str = "system-000003.flac";
    let root = tempfile::tempdir()?;
    eprintln!("Electron 0.2.5 / Rust: {provider} {case:?}");
    let encrypted = !matches!(case, Case::Plain);
    let protected = matches!(case, Case::ProtectedLibrary);
    electron_sync(provider, server, root.path(), "seed", case)?;
    remote.verify_connection()?;
    let original = remote.head(false)?.unwrap();
    assert!(original.manifest.is_some());
    let original_writes = writes();
    let mut library = Library::open_writable(root.path().join("rust"))?;
    let options = |mode| Options {
        mode,
        audio: true,
        encrypted,
        passphrase: PASSWORD,
    };
    assert_eq!(
        synchronize(&mut library, &mut remote, options(Mode::Existing))?,
        Report {
            pulled: 1,
            pushed: 0
        }
    );
    assert_eq!(writes(), original_writes);
    assert_eq!(library.get(ID).unwrap().title, "Electron 0.2.5 recording");
    assert_eq!(library.read_audio(ID, MIC)?, b"Electron microphone bytes");

    let mut tracks = serde_json::to_value(&library.get(ID).unwrap().tracks)?;
    tracks.as_array_mut().unwrap().extend([
        json!({"name": SYSTEM, "channel": "system", "start": 0, "samples": 16000}),
        json!({"name": LATER, "channel": "system", "start": 1, "samples": 16000}),
    ]);
    library.write_audio(ID, SYSTEM, b"Rust system audio bytes")?;
    library.write_audio(ID, LATER, b"Rust later system audio bytes")?;
    library.update(ID, json!({"title":"Edited in Rust","tracks":tracks}))?;
    assert_eq!(
        synchronize(&mut library, &mut remote, options(Mode::Normal))?,
        Report {
            pulled: 0,
            pushed: 1
        }
    );
    let newer = remote.head(false)?.unwrap();
    assert_ne!(newer.commit, original.commit);
    let raw = remote.read_blob(newer.manifest.as_deref().unwrap())?;
    let envelope = Envelope::open(encrypted, PASSWORD, Some(&raw))?;
    let manifest = Manifest::decode(&raw, &envelope)?;
    let [(_, files)] = manifest.items.as_slice() else {
        panic!("one record expected in the archive");
    };
    // Fail after the first missing block has been downloaded and staged.
    let [Audio(mic, _, _), Audio(system, _, _), Audio(later, _, sha)] = files.as_slice() else {
        panic!("three audio blocks expected in the archive");
    };
    assert_eq!(
        [mic.as_str(), system.as_str(), later.as_str()],
        [MIC, SYSTEM, LATER]
    );
    network.arm(Disconnect::Download(sha.clone()));
    let writes_after_edit = writes();
    // The old device is one revision behind. Importing it must not turn
    // the newer remote edit into a conflict with its unchanged ancestor.
    let profile = root.path().join("imported");
    let mut first = Library::open_writable(profile.join("vault"))?;
    first.remember_location(&profile)?;
    let source = crate::ImportSource::from_folder(&root.path().join("electron"))?;
    assert_eq!(source.protected(), protected);
    first.import_library_copy(&profile, &source, protected.then_some(PASSWORD))?;
    let location = crate::library_location(&profile, None)?;
    let reopen = || {
        if protected {
            Library::open_writable_with_password(&location, PASSWORD)
        } else {
            Library::open_writable(&location)
        }
    };
    let mut imported = reopen()?;
    assert_eq!(imported.encrypted(), protected);
    assert_eq!(imported.settings()["repo"], "");
    assert_eq!(imported.settings()["syncEndpoint"], "");
    assert_eq!(imported.get(ID).unwrap().title, "Electron 0.2.5 recording");
    assert!(imported.settings()["keys"]["token"].is_null());
    let before_files = fs::read_dir(&location)?.count();
    assert_interrupted(synchronize(
        &mut imported,
        &mut remote,
        options(Mode::Existing),
    ));
    assert_eq!(fs::read_dir(&location)?.count(), before_files);
    assert_eq!(remote.head(false)?.unwrap().commit, newer.commit);
    assert_eq!(writes(), writes_after_edit);
    drop(imported);
    let mut imported = reopen()?;
    assert_eq!(imported.get(ID).unwrap().title, "Electron 0.2.5 recording");
    assert_eq!(imported.read_audio(ID, MIC)?, b"Electron microphone bytes");
    assert!(matches!(
        imported.read_audio(ID, SYSTEM),
        Err(Error::NotFound)
    ));
    assert_eq!(
        synchronize(&mut imported, &mut remote, options(Mode::Existing))?,
        Report {
            pulled: 1,
            pushed: 0
        }
    );
    assert_eq!(imported.entries().len(), 1);
    assert_eq!(imported.get(ID).unwrap().title, "Edited in Rust");
    assert_eq!(imported.read_audio(ID, SYSTEM)?, b"Rust system audio bytes");
    assert_eq!(
        imported.read_audio(ID, LATER)?,
        b"Rust later system audio bytes"
    );
    electron_sync(provider, server, root.path(), "verify", case)?;
    assert_eq!(remote.head(false)?.unwrap().commit, newer.commit);
    assert_eq!(writes(), writes_after_edit);

    electron_sync(provider, server, root.path(), "edit-remote", case)?;
    let remote_edit = remote.head(false)?.unwrap().commit;
    assert_ne!(remote_edit, newer.commit);
    let writes_after_remote_edit = writes();
    assert_eq!(
        synchronize(&mut imported, &mut remote, options(Mode::Normal))?,
        Report {
            pulled: 1,
            pushed: 0
        }
    );
    assert_eq!(imported.entries().len(), 1);
    assert_eq!(
        imported.get(ID).unwrap().description.as_deref(),
        Some("Electron external update")
    );
    assert_eq!(remote.head(false)?.unwrap().commit, remote_edit);
    assert_eq!(writes(), writes_after_remote_edit);

    imported.update(ID, json!({"notes":"Rust competing edit"}))?;
    electron_sync(provider, server, root.path(), "edit", case)?;
    let edited = remote.head(false)?.unwrap().commit;
    assert_ne!(edited, remote_edit);
    network.arm(Disconnect::Published);
    assert_interrupted(synchronize(
        &mut imported,
        &mut remote,
        options(Mode::Normal),
    ));
    let conflicted = remote.head(false)?.unwrap().commit;
    assert_ne!(conflicted, edited);
    let writes_after_conflict = writes();
    drop(imported);
    let mut imported = reopen()?;
    assert_eq!(imported.entries().len(), 1);
    assert_eq!(imported.get(ID).unwrap().notes, "Rust competing edit");
    let report = synchronize(&mut imported, &mut remote, options(Mode::Normal))?;
    assert_eq!(report.pushed, 0);
    assert!(matches!(report.pulled, 1 | 2));
    let notes = |lib: &Library| -> BTreeMap<String, String> {
        lib.entries()
            .into_iter()
            .map(|e| (e.id.clone(), e.notes.clone()))
            .collect()
    };
    let conflicting = notes(&imported);
    assert_eq!(conflicting.len(), 2);
    assert!(conflicting.contains_key(ID));
    assert!(
        conflicting
            .values()
            .any(|note| note == "Rust competing edit")
    );
    assert!(
        conflicting
            .values()
            .any(|note| note == "Electron competing edit")
    );
    for id in conflicting.keys() {
        if id != ID {
            assert_eq!(imported.get(id).unwrap().extra["syncConflictOf"], ID);
        }
        assert_eq!(imported.read_audio(id, MIC)?, b"Electron microphone bytes");
        assert_eq!(imported.read_audio(id, SYSTEM)?, b"Rust system audio bytes");
        assert_eq!(
            imported.read_audio(id, LATER)?,
            b"Rust later system audio bytes"
        );
    }
    let state = |values: &BTreeMap<String, String>| -> Result<()> {
        fs::write(
            root.path().join("expected-notes.json"),
            serde_json::to_vec(values)?,
        )?;
        Ok(())
    };
    state(&conflicting)?;
    electron_sync(provider, server, root.path(), "check-conflict", case)?;
    assert_eq!(remote.head(false)?.unwrap().commit, conflicted);
    assert_eq!(writes(), writes_after_conflict);

    imported.update(ID, json!({"notes":"Rust edit during deletion"}))?;
    electron_sync(provider, server, root.path(), "delete", case)?;
    assert_eq!(
        synchronize(&mut imported, &mut remote, options(Mode::Normal))?,
        Report {
            pushed: 1,
            pulled: 2
        }
    );
    assert!(imported.get(ID).is_none());
    assert!(matches!(imported.read_audio(ID, MIC), Err(Error::NotFound)));
    let surviving = notes(&imported);
    assert_eq!(surviving.len(), 2);
    for (id, note) in &conflicting {
        if id != ID {
            assert_eq!(surviving[id], *note);
        }
    }
    assert!(
        surviving
            .values()
            .any(|note| note == "Rust edit during deletion")
    );
    let finished = remote.head(false)?.unwrap().commit;
    let writes_after_delete = writes();
    state(&surviving)?;
    electron_sync(provider, server, root.path(), "check-deletion", case)?;
    drop(imported);
    let mut imported = reopen()?;
    assert_eq!(notes(&imported), surviving);
    assert_eq!(
        synchronize(&mut imported, &mut remote, options(Mode::Normal))?,
        Report::default()
    );
    assert_eq!(notes(&imported), surviving);
    assert_eq!(remote.head(false)?.unwrap().commit, finished);
    assert_eq!(writes(), writes_after_delete);
    Ok(())
}

fn assert_interrupted(result: Result<Report>) {
    match result {
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::ConnectionReset => {}
        other => panic!("expected a dropped connection, got {other:?}"),
    }
}
