//! Chromium clients contact a local Unix socket before examining the PID.
//! Keeping a PID symlink alone is insufficient for a non-Chromium process.
//! The listener only acknowledges a second launch. Never execute, save, or
//! relay a caller's working directory, arguments, or additional data.
use super::{Context, Path, Result, ensure};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{PermissionsExt, symlink},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

struct Link {
    path: PathBuf,
    target: PathBuf,
}
impl Link {
    fn new(profile: &Path, name: &str, target: PathBuf) -> Result<Self> {
        let path = profile.join(name);
        symlink(&target, &path).context("Profile in use by Resona")?;
        Ok(Self { path, target })
    }
    fn owned(&self) -> bool {
        fs::read_link(&self.path).is_ok_and(|t| t == self.target)
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.owned() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn target(path: &Path) -> io::Result<Option<PathBuf>> {
    match fs::read_link(path) {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// Claim holds native.lock. Chromium does not, so retain SingletonLock until
// the other two links have been retired and never follow a link to delete
// files outside this profile. A crash can interrupt creation or teardown.
fn recover(profile: &Path, host: &str) -> Result<()> {
    let lock = profile.join("SingletonLock");
    let Some(owner) = target(&lock)? else {
        return Ok(());
    };
    let pid = owner
        .to_str()
        .and_then(|s| s.strip_prefix(host))
        .and_then(|s| s.strip_prefix('-'))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&pid| owner == PathBuf::from(format!("{host}-{pid}")))
        .filter(|&pid| resona_platform::owner_exited(pid))
        .context("Unknown or live profile owner")?;

    let cookie_path = profile.join("SingletonCookie");
    let socket_path = profile.join("SingletonSocket");
    let cookie = target(&cookie_path)?;
    let socket = target(&socket_path)?;
    if let Some(value) = &cookie {
        let value = value.to_str().context("Malformed cookie")?;
        ensure!(
            value.len() == 32 && uuid::Uuid::try_parse(value).is_ok(),
            "Foreign cookie"
        );
    }
    if let Some(path) = &socket {
        let dir = path.parent().context("Missing socket directory")?;
        ensure!(
            cookie.is_some()
                && dir.parent() == Some(Path::new("/tmp"))
                && dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with("resona-"))
                && path.file_name().is_some_and(|s| s == "SingletonSocket"),
            "Foreign profile socket"
        );
        if let Some(peer) = target(&dir.join("SingletonCookie"))? {
            ensure!(cookie.as_ref() == Some(&peer), "Mismatched cookie");
        }
        // The temporary directory may already have disappeared on reboot.
        ensure!(
            matches!(UnixStream::connect(path), Err(e) if matches!(e.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound)),
            "Profile socket still active"
        );
    }
    for (path, expected) in [
        (socket_path, socket),
        (cookie_path, cookie),
        (lock.clone(), Some(owner.clone())),
    ] {
        if let Some(expected) = expected {
            ensure!(
                target(&lock)?.as_ref() == Some(&owner)
                    && target(&path)?.as_ref() == Some(&expected)
                    && resona_platform::owner_exited(pid),
                "Profile owner changed"
            );
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

pub(in crate::profile) struct Lease {
    pub(in crate::profile) reopens: async_channel::Receiver<()>,
    _socket: Link,
    _cookie: Link,
    _lock: Link,
    _directory: tempfile::TempDir,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Lease {
    /// Ask the verified local owner to show its own window. Never relay
    /// arguments, a working directory, a profile path or any user data.
    pub(in crate::profile) fn reopen(profile: &Path) -> bool {
        let send = || -> Option<()> {
            let socket = target(&profile.join("SingletonSocket")).ok()??;
            let dir = socket.parent()?;
            let cookie = target(&profile.join("SingletonCookie")).ok()??;
            if dir.parent()? != Path::new("/tmp")
                || !dir.file_name()?.to_str()?.starts_with("resona-")
                || socket.file_name()? != "SingletonSocket"
                || cookie.to_str()?.len() != 32
                || target(&dir.join("SingletonCookie")).ok()?? != cookie
            {
                return None;
            }
            let mut peer = UnixStream::connect(&socket).ok()?;
            peer.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
            peer.write_all(b"RAISE\0").ok()?;
            let mut reply = [0; 3];
            peer.read_exact(&mut reply).ok()?;
            (reply == *b"ACK").then_some(())
        };
        send().is_some()
    }

    pub(in crate::profile) fn acquire(profile: &Path) -> Result<Self> {
        let hostname = Command::new("/bin/hostname").output()?;
        let name = std::str::from_utf8(&hostname.stdout)?.trim();
        ensure!(
            hostname.status.success() && !name.is_empty() && !name.contains('/'),
            "Invalid host name"
        );
        let target = PathBuf::from(format!("{name}-{}", std::process::id()));
        // Avoid long per-user cache paths which exceed sockaddr_un.sun_path.
        let directory = tempfile::Builder::new()
            .prefix("resona-")
            .tempdir_in("/tmp")?;
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
        let socket = directory.path().join("SingletonSocket");
        let listener = UnixListener::bind(&socket)?;
        let cookie = PathBuf::from(uuid::Uuid::new_v4().simple().to_string());
        symlink(&cookie, directory.path().join("SingletonCookie"))?;
        recover(profile, name).context("Profile in use by Resona")?;
        let lock = Link::new(profile, "SingletonLock", target)?;
        let cookie = Link::new(profile, "SingletonCookie", cookie)?;
        let socket = Link::new(profile, "SingletonSocket", socket)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let (raise, reopens) = async_channel::bounded(1);
        let worker = thread::Builder::new()
            .name("profile-launch".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    match stream {
                        Ok(mut stream) => {
                            let _ = acknowledge(&mut stream, &raise);
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;
        let lease = Self {
            reopens,
            _socket: socket,
            _cookie: cookie,
            _lock: lock,
            _directory: directory,
            stop,
            worker: Some(worker),
        };
        ensure!(
            lease._lock.owned() && lease._cookie.owned() && lease._socket.owned(),
            "Profile changed during startup"
        );
        Ok(lease)
    }
}

fn acknowledge(stream: &mut UnixStream, raise: &async_channel::Sender<()>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut prefix = [0; 6];
    stream.read_exact(&mut prefix)?;
    if prefix == *b"RAISE\0" {
        if !matches!(
            raise.try_send(()),
            Err(async_channel::TrySendError::Closed(_))
        ) {
            stream.write_all(b"ACK")?;
        }
    } else if prefix == *b"START\0" {
        // Drain the bounded launch request without interpreting command lines.
        io::copy(&mut stream.take(1024 * 1024), &mut io::sink())?;
        stream.write_all(b"ACK")?;
    }
    Ok(())
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if UnixStream::connect(&self._socket.target).is_ok()
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_launch_requests_only_the_matching_window() -> Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let first = Lease::acquire(a.path())?;
        let other = Lease::acquire(b.path())?;
        assert!(Lease::reopen(a.path()));
        assert!(Lease::reopen(a.path()));
        assert!(first.reopens.try_recv().is_ok());
        assert!(first.reopens.try_recv().is_err());
        assert!(other.reopens.try_recv().is_err());
        drop(first);
        assert!(!Lease::reopen(a.path()));
        Ok(())
    }

    fn exited_pid() -> Result<u32> {
        let mut child = Command::new("/usr/bin/true").spawn()?;
        let pid = child.id();
        ensure!(child.wait()?.success() && resona_platform::owner_exited(pid));
        Ok(pid)
    }

    #[test]
    fn refuses_unknown_owner_and_non_links_without_modifying_them() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("SingletonLock");
        let cookie = dir.path().join("SingletonCookie");
        let pid = exited_pid()?;
        for name in [
            format!("other-host-{pid}"),
            format!("local-host-{}", std::process::id()),
            "local-host-0".into(),
            "local-host-unknown".into(),
            "local-host-4294967295".into(),
        ] {
            let _guard = Link::new(dir.path(), "SingletonLock", name.clone().into())?;
            ensure!(recover(dir.path(), "local-host").is_err());
            ensure!(fs::read_link(&lock)? == Path::new(&name));
        }
        let guard = Link::new(
            dir.path(),
            "SingletonLock",
            format!("local-host-{pid}").into(),
        )?;
        fs::write(&cookie, "unrelated")?;
        ensure!(recover(dir.path(), "local-host").is_err());
        ensure!(guard.owned() && fs::read(&cookie)? == b"unrelated");
        Ok(())
    }

    #[test]
    fn stale_pid_does_not_override_a_live_socket_or_mismatched_cookie() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let dir = tempfile::Builder::new()
            .prefix("resona-")
            .tempdir_in("/tmp")?;
        let socket = dir.path().join("SingletonSocket");
        let listener = UnixListener::bind(&socket)?;
        let cookie = PathBuf::from(uuid::Uuid::new_v4().simple().to_string());
        let lock = Link::new(
            profile.path(),
            "SingletonLock",
            format!("local-{}", exited_pid()?).into(),
        )?;
        let key = Link::new(profile.path(), "SingletonCookie", cookie.clone())?;
        let peer = Link::new(profile.path(), "SingletonSocket", socket)?;
        let remote = Link::new(dir.path(), "SingletonCookie", cookie)?;
        ensure!(recover(profile.path(), "local").is_err());
        ensure!(lock.owned() && peer.owned() && key.owned());
        drop((listener, remote));
        symlink("changed", dir.path().join("SingletonCookie"))?;
        ensure!(recover(profile.path(), "local").is_err());
        ensure!(lock.owned() && peer.owned() && key.owned());
        drop(dir);
        recover(profile.path(), "local")?;
        ensure!(fs::read_dir(profile.path())?.next().is_none());
        Ok(())
    }
}
