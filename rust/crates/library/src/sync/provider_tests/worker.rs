//! Exercise the unmodified beta16 Worker through stdin/stdout. The optional
//! RESONA_WORKER_RUNTIME=workerd backend runs Miniflare with SQLite and R2.
use super::{Cloudflare, Error, Http, Mutex, Result, Transport, blob_sha256};
use crate::{
    Entry, Library,
    sync::{Mode, Options, check_connection, synchronize},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

const ROOT: &str = "https://synthetic.invalid";
const TOKEN: &str = "synthetic-library-one-for-local-worker";
struct Server {
    child: Child,
    lines: BufReader<ChildStdout>,
    writes: usize,
}
impl Server {
    fn start() -> Self {
        let mut child = Command::new("node")
            .args(["--import", "tsx", "tests/worker.mjs"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            lines,
            writes: 0,
        }
    }
    fn client(server: &Arc<Mutex<Self>>, library: &str, token: &'static str) -> Result<Cloudflare> {
        let mut provider = Cloudflare::new(ROOT, library, token)?;
        provider.client = Box::new(Endpoint(Arc::clone(server), token));
        Ok(provider)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

struct Endpoint(Arc<Mutex<Server>>, &'static str);
impl Http for Endpoint {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        assert!(url.starts_with("https://synthetic.invalid/v1/libraries/"));
        let mut server = self.0.lock().unwrap();
        if method != "GET" {
            server.writes += 1;
        }
        let input = server.child.stdin.as_mut().unwrap();
        let request =
            json!({"method":method,"url":url,"body":STANDARD.encode(body),"token":self.1});
        writeln!(input, "{request}")?;
        input.flush()?;
        let mut line = String::new();
        assert_ne!(server.lines.read_line(&mut line)?, 0, "worker stopped");
        let response: Value = serde_json::from_str(&line)?;
        let status = response["status"].as_u64().unwrap() as u16;
        if !(200..300).contains(&status) {
            return Err(Error::Http(status));
        }
        let bytes = STANDARD.decode(response["body"].as_str().unwrap()).unwrap();
        assert!(bytes.len() as u64 <= limit);
        Ok(bytes)
    }
}

struct Contender {
    endpoint: Endpoint,
    gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    conflicts: Arc<AtomicUsize>,
}

impl Http for Contender {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        if method == "PUT"
            && url.ends_with("/head")
            && let Some((send, receive)) = self.gate.lock().unwrap().take()
        {
            // Both clients read the same head and stage their own blobs.
            // The second publication must fail CAS and restart the merge.
            send.send(()).map_err(|_| Error::Changed)?;
            receive
                .recv_timeout(Duration::from_secs(30))
                .map_err(|_| Error::Changed)?;
        }
        let result = self.endpoint.request(method, url, body, limit);
        if matches!(result, Err(Error::Http(409))) {
            self.conflicts.fetch_add(1, Ordering::SeqCst);
        }
        result
    }
}

struct AdvanceHead(Endpoint, Arc<AtomicUsize>);

impl Http for AdvanceHead {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        if method == "PUT"
            && let Some(library) = url.strip_suffix("/head")
        {
            let current: Value =
                serde_json::from_slice(&self.0.request("GET", library, &[], 65536)?)?;
            let head = &current["head"];
            let command =
                json!({"expected":head["commit"],"manifest":head["manifest"],"objects":[]});
            self.0
                .request("PUT", url, &serde_json::to_vec(&command)?, limit)?;
        }
        let result = self.0.request(method, url, body, limit);
        if matches!(result, Err(Error::Http(409))) {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
        result
    }
}

#[test]
#[ignore = "runs original TypeScript Cloudflare Worker on local Node SQLite"]
fn beta_worker_auth_limits_cas_and_two_device_restore() -> Result<()> {
    let worker = Arc::new(Mutex::new(Server::start()));
    let mut one = Server::client(&worker, "one", TOKEN)?;
    let mut wrong = Server::client(&worker, "two", TOKEN)?;
    assert!(matches!(wrong.verify_connection(), Err(Error::Http(401))));
    let mut other = Server::client(&worker, "two", "synthetic-library-two-for-local-worker")?;
    assert_ne!(one.verify_connection()?, other.verify_connection()?);
    let initial = one.head(true)?.unwrap();
    let test = one.write_blob(b"first")?;
    assert_eq!(test, blob_sha256(b"first"));
    assert!(matches!(other.read_blob(&test), Err(Error::Http(404))));
    assert!(matches!(
        one.write_blob(&vec![0; 16 * 1024 * 1024 + 1]),
        Err(Error::InvalidArchive)
    ));
    assert!(matches!(
        one.publish(&initial, &test, &vec![test.clone(); 10_001]),
        Err(Error::InvalidArchive)
    ));
    assert!(matches!(
        one.publish(&initial, &test, &["1".repeat(64)]),
        Err(Error::Http(422))
    ));
    let opts = |mode| Options {
        mode,
        encrypted: true,
        passphrase: "synthetic-passphrase",
        audio: true,
    };
    assert!(!check_connection(&mut one, opts(Mode::New))?);
    let (a, b) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let mut source = Library::open_writable(a.path())?;
    let mut destination = Library::open_writable(b.path())?;
    let mut e = Entry::new("meeting", "Одна запись");
    let id = e.id.clone();
    e.status = "ready".into();
    source.put(e)?;
    source.write_audio(&id, "mic-000001.flac", b"fLaC-test")?;
    assert_eq!(
        synchronize(&mut source, &mut one, opts(Mode::New))?.pushed,
        1
    );
    let committed = one.head(false)?.unwrap();
    assert_ne!(committed.commit, "0");
    assert!(!one.publish(&initial, &test, &[])?);
    assert_eq!(one.head(false)?.unwrap().commit, committed.commit);
    assert!(matches!(
        check_connection(
            &mut one,
            Options {
                passphrase: "wrong",
                ..opts(Mode::Existing)
            }
        ),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        check_connection(
            &mut one,
            Options {
                encrypted: false,
                ..opts(Mode::Existing)
            }
        ),
        Err(Error::EncryptionMismatch)
    ));
    assert_eq!(
        synchronize(&mut destination, &mut one, opts(Mode::Existing))?.pulled,
        1
    );
    assert_eq!(destination.get(&id).unwrap().title, "Одна запись");
    assert_eq!(
        destination.read_audio(&id, "mic-000001.flac")?,
        b"fLaC-test"
    );
    assert!(other.head(false)?.is_none());
    source.update(&id, json!({"notes":"from one"}))?;
    destination.update(&id, json!({"notes":"from two"}))?;
    let conflicts = Arc::new(AtomicUsize::new(0));
    let (a_tx, a_rx) = mpsc::channel();
    let (b_tx, b_rx) = mpsc::channel();
    let contender = |gate| -> Result<Cloudflare> {
        let mut provider = Cloudflare::new(ROOT, "one", TOKEN)?;
        provider.client = Box::new(Contender {
            endpoint: Endpoint(worker.clone(), TOKEN),
            gate: Mutex::new(Some(gate)),
            conflicts: conflicts.clone(),
        });
        Ok(provider)
    };
    let mut left = contender((a_tx, b_rx))?;
    let mut right = contender((b_tx, a_rx))?;
    std::thread::scope(|scope| -> Result<()> {
        let first = scope.spawn(|| synchronize(&mut source, &mut left, opts(Mode::Normal)));
        let second = scope.spawn(|| synchronize(&mut destination, &mut right, opts(Mode::Normal)));
        first.join().unwrap()?;
        second.join().unwrap()?;
        Ok(())
    })?;
    assert_eq!(conflicts.load(Ordering::SeqCst), 1);
    for lib in [&mut source, &mut destination] {
        synchronize(lib, &mut one, opts(Mode::Normal))?;
        let mut notes = lib
            .entries()
            .into_iter()
            .map(|e| e.notes.as_str())
            .collect::<Vec<_>>();
        notes.sort_unstable();
        assert_eq!(notes, ["from one", "from two"]);
        for item in lib.entries() {
            assert_eq!(lib.read_audio(&item.id, "mic-000001.flac")?, b"fLaC-test");
        }
    }
    let original = one.head(false)?.unwrap().manifest;
    let mut competing = Cloudflare::new(ROOT, "one", TOKEN)?;
    let retries = Arc::new(AtomicUsize::new(0));
    competing.client = Box::new(AdvanceHead(
        Endpoint(worker.clone(), TOKEN),
        retries.clone(),
    ));
    source.update(&id, json!({"description":"not lost on retry"}))?;
    assert!(matches!(
        synchronize(&mut source, &mut competing, opts(Mode::Normal)),
        Err(Error::Changed)
    ));
    assert_eq!(retries.load(Ordering::SeqCst), 5);
    assert_eq!(one.head(false)?.unwrap().manifest, original);
    synchronize(&mut source, &mut one, opts(Mode::Normal))?;
    synchronize(&mut destination, &mut one, opts(Mode::Normal))?;
    assert_eq!(
        destination.get(&id).unwrap().description.as_deref(),
        Some("not lost on retry")
    );
    Ok(())
}

#[test]
#[ignore = "Runs the Electron 0.2.5 client against the local TypeScript Worker"]
fn cloudflare_electron_025_roundtrip_plain_and_encrypted() -> Result<()> {
    for case in super::roundtrip::CASES {
        let worker = Arc::new(Mutex::new(Server::start()));
        let endpoint = Endpoint(worker.clone(), TOKEN);
        let network = super::roundtrip::Network::default();
        let mut cloudflare = Server::client(&worker, "one", TOKEN)?;
        cloudflare.client = network.wrap(Endpoint(worker.clone(), TOKEN));
        super::roundtrip::check(
            "cloudflare",
            &endpoint,
            cloudflare,
            &network,
            || worker.lock().unwrap().writes,
            case,
        )?;
    }
    Ok(())
}
