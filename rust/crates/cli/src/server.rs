use crate::{
    Endpoint, endpoint_path,
    protocol::{Snapshot, enabled},
    runtime,
};
use resona_library::Library;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, RwLock, mpsc},
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{Semaphore, oneshot},
    time::timeout,
};

type Shared = Arc<RwLock<Snapshot>>;

pub struct CliServer {
    snapshot: Shared,
    stop: Option<oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<io::Result<()>>>,
}

fn secret<const N: usize>() -> io::Result<String> {
    let mut random = [0; N];
    getrandom::fill(&mut random)
        .map_err(|_| io::Error::other("Secure random generator unavailable"))?;
    Ok(random.iter().map(|n| format!("{n:02x}")).collect())
}

impl CliServer {
    /// Start only after acquiring exclusive ownership of the writable profile.
    /// Drop the handle before yielding to the other channel or entering preview.
    pub fn start(profile: impl AsRef<Path>, lib: &Library) -> io::Result<Self> {
        if !enabled(lib) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let profile = profile.as_ref().to_path_buf();
        if !fs::symlink_metadata(&profile)?.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let endpoint = Endpoint {
            path: endpoint_path(&secret::<12>()?),
            token: secret::<32>()?,
        };
        let snapshot = Arc::new(RwLock::new(Snapshot::from_library(lib)));
        let shared = snapshot.clone();
        let (stop, shutdown) = oneshot::channel();
        let (started, waiting) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("Resona CLI".into())
            .spawn(move || {
                let runtime = runtime()?;
                runtime.block_on(async move {
                    let listener = Listener::bind(&endpoint.path)?;
                    let _file = EndpointFile::publish(&profile, &endpoint)?;
                    if started.send(()).is_err() {
                        return Ok(());
                    }
                    tokio::select! {
                        biased;
                        _=shutdown=>Ok(()),
                        result=serve(listener,shared,endpoint.token)=>result,
                    }
                })
            })?;
        if waiting.recv().is_err() {
            worker
                .join()
                .map_err(|_| io::Error::other("CLI worker failed"))??;
            return Err(io::Error::other("Could not start CLI"));
        }
        Ok(Self {
            snapshot,
            stop: Some(stop),
            worker: Some(worker),
        })
    }

    /// Call after committing changes to the library or preferences. The server
    /// keeps only searchable content and never receives provider credentials.
    pub fn refresh(&mut self, lib: &Library) -> io::Result<()> {
        if !enabled(lib) {
            return self.stop();
        }
        if !self.is_running() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.snapshot
            .write()
            .map_err(|_| io::Error::other("CLI state unavailable"))?
            .refresh(lib);
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("CLI worker failed"))??;
        }
        Ok(())
    }
}

impl Drop for CliServer {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

struct EndpointFile {
    path: PathBuf,
    bytes: Vec<u8>,
}
impl EndpointFile {
    fn publish(profile: &Path, endpoint: &Endpoint) -> io::Result<Self> {
        let path = profile.join("agent.json");
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.is_file()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let bytes = serde_json::to_vec(endpoint)?;
        let mut temp = tempfile::NamedTempFile::new_in(profile)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|e| e.error)?;
        Ok(Self { path, bytes })
    }
}
impl Drop for EndpointFile {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.is_file() && m.len() == self.bytes.len() as u64)
            && fs::read(&self.path).is_ok_and(|bytes| bytes == self.bytes)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

#[cfg(windows)]
struct Listener {
    next: NamedPipeServer,
    path: String,
}
#[cfg(windows)]
impl Listener {
    fn new_pipe(path: &str, first: bool) -> io::Result<NamedPipeServer> {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create(path)
    }
    fn bind(path: &str) -> io::Result<Self> {
        Ok(Self {
            next: Self::new_pipe(path, true)?,
            path: path.into(),
        })
    }
    async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        self.next.connect().await?;
        Ok(std::mem::replace(
            &mut self.next,
            Self::new_pipe(&self.path, false)?,
        ))
    }
}

#[cfg(unix)]
struct Listener {
    next: tokio::net::UnixListener,
    path: PathBuf,
}
#[cfg(unix)]
impl Listener {
    fn bind(path: &str) -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let listener = Self {
            next: tokio::net::UnixListener::bind(path)?,
            path: path.into(),
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }
    async fn accept(&mut self) -> io::Result<tokio::net::UnixStream> {
        self.next.accept().await.map(|(stream, _)| stream)
    }
}
#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

async fn serve(mut listener: Listener, state: Shared, token: String) -> io::Result<()> {
    let permits = Arc::new(Semaphore::new(8));
    let token = Arc::new(token);
    loop {
        let stream = listener.accept().await?;
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            continue;
        };
        let token = token.clone();
        let state = state.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = handle(stream, state, token).await;
        });
    }
}

async fn handle(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    state: Shared,
    token: Arc<String>,
) -> io::Result<()> {
    const IDLE: Duration = Duration::from_secs(5);
    let mut input = vec![];
    let mut buf = [0; 4096];
    loop {
        let n = timeout(IDLE, stream.read(&mut buf)).await??;
        if n == 0 {
            return Ok(());
        }
        input.extend_from_slice(&buf[..n]);
        // Node's setEncoding('utf8') counts UTF-16 units on each chunk,
        // including a request whose sender has not written the LF yet.
        if input.len() > 10_000 && String::from_utf8_lossy(&input).encode_utf16().count() > 10_000 {
            return Ok(());
        }
        if !buf[..n].contains(&b'\n') {
            continue;
        }
        let input = String::from_utf8_lossy(&input);
        let response = state
            .read()
            .map_err(|_| io::Error::other("CLI state unavailable"))?
            .respond(&input, &token);
        timeout(IDLE, stream.write_all(response.as_bytes())).await??;
        stream.shutdown().await?;
        return Ok(());
    }
}
