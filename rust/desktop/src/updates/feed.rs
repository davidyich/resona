//! GitHub is queried only after the user asks for an update. Private
//! credentials never cross a redirect or enter an error/status message.
use super::{Issue, Job, Result, release::REPO};
use std::{io::Read, time::Duration};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

pub(super) type Sink<'a> = dyn FnMut(&[u8]) -> Result<()> + 'a;
pub(super) trait Feed {
    fn stream(&mut self, id: Option<u64>, job: &Job, sink: &mut Sink<'_>) -> Result<()>;
}

pub(super) enum Github {
    #[cfg(not(feature = "test-channel"))]
    Public,
    #[cfg(feature = "test-channel")]
    Private(Option<String>),
}
impl Github {
    pub fn from_profile(_profile: &crate::Profile) -> Result<Self> {
        if cfg!(test) {
            return Err(Issue::Network);
        }
        #[cfg(not(feature = "test-channel"))]
        {
            Ok(Self::Public)
        }
        #[cfg(feature = "test-channel")]
        {
            crate::test_tools::update_token(_profile)
                .map(Self::Private)
                .map_err(|_| Issue::Access)
        }
    }
}

fn endpoint(id: Option<u64>) -> (String, &'static str) {
    let path = format!("repos/{REPO}/releases");
    match id {
        Some(id) => (format!("{path}/assets/{id}"), "application/octet-stream"),
        None => (
            format!("{path}?per_page=100"),
            "application/vnd.github+json",
        ),
    }
}

pub(super) struct Response {
    pub code: u16,
    pub location: Option<String>,
    pub body: Box<dyn Read>,
}
pub(super) fn exchange(
    id: Option<u64>,
    token: Option<&str>,
    mut get: impl FnMut(&str, &str, Option<&str>) -> Result<Response>,
) -> Result<Box<dyn Read>> {
    let (path, accept) = endpoint(id);
    let mut reply = get(&format!("https://api.github.com/{path}"), accept, token)?;
    if matches!(reply.code, 401 | 403 | 404) {
        return Err(Issue::Access);
    }
    if id.is_some() && reply.code == 302 {
        let cdn = Url::parse(reply.location.as_deref().ok_or(Issue::Package)?)
            .map_err(|_| Issue::Package)?;
        if cdn.scheme() != "https"
            || !cdn
                .host_str()
                .is_some_and(|host| host.ends_with(".githubusercontent.com"))
            || !cdn.username().is_empty()
            || cdn.password().is_some()
            || cdn.port().is_some()
        {
            return Err(Issue::Package);
        }
        reply = get(cdn.as_str(), accept, None)?;
    }
    if reply.code != 200 {
        return Err(Issue::Network);
    }
    Ok(reply.body)
}

impl Feed for Github {
    fn stream(&mut self, id: Option<u64>, job: &Job, sink: &mut Sink<'_>) -> Result<()> {
        job.check()?;
        let token = match self {
            #[cfg(not(feature = "test-channel"))]
            Self::Public => None,
            #[cfg(feature = "test-channel")]
            Self::Private(Some(token)) => Some(token.as_str()),
            #[cfg(feature = "test-channel")]
            Self::Private(None) => return cli(id, job, sink),
        };
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let client = ureq::Agent::config_builder()
            .https_only(true)
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_body(Some(Duration::from_secs(20)))
            .timeout_global(Some(job.remaining()?))
            .build()
            .new_agent();
        let mut reader = exchange(id, token, |url, accept, token| {
            job.check()?;
            let mut request = client
                .get(url)
                .header("Accept", accept)
                .header("User-Agent", "Resona");
            if let Some(token) = token {
                request = request.header("Authorization", format!("Bearer {token}"));
            }
            let reply = request.call().map_err(|_| Issue::Network)?;
            let code = reply.status().as_u16();
            let location = reply
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            Ok(Response {
                code,
                location,
                body: Box::new(reply.into_body().into_reader()),
            })
        })?;
        let mut block = vec![0; 64 * 1024];
        loop {
            job.check()?;
            let n = reader.read(&mut block).map_err(|_| Issue::Network)?;
            if n == 0 {
                break;
            }
            sink(&block[..n])?;
        }
        job.check()
    }
}

#[cfg(feature = "test-channel")]
fn cli(id: Option<u64>, job: &Job, sink: &mut Sink<'_>) -> Result<()> {
    use std::{
        path::PathBuf,
        process::{Command, Stdio},
        sync::mpsc::{self, RecvTimeoutError},
    };
    #[cfg(windows)]
    let executable = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("GitHub CLI").join("gh.exe"))
        .find(|p| p.is_file());
    #[cfg(not(windows))]
    let executable = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file());
    let mut command = Command::new(executable.ok_or(Issue::Access)?);
    let (path, accept) = endpoint(id);
    command
        .args([
            "api",
            "--hostname",
            "github.com",
            "-H",
            &format!("Accept: {accept}"),
            &path,
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| Issue::Access)?;
    let mut output = child.stdout.take().expect("piped stdout");
    let (tx, rx) = mpsc::sync_channel(2);
    // Keep cancellation responsive even when gh is blocked on the network.
    let pump = std::thread::spawn(move || {
        loop {
            let mut buf = vec![0; 64 * 1024];
            match output.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    buf.truncate(n);
                    if tx.send(Ok(buf)).is_err() {
                        break;
                    }
                }
                Err(_) => {
                    let _ = tx.send(Err(Issue::Access));
                    break;
                }
            }
        }
    });
    let outcome = (|| {
        loop {
            job.check()?;
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(block) => sink(&block?)?,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        loop {
            job.check()?;
            match child.try_wait().map_err(|_| Issue::Access)? {
                Some(status) => {
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(Issue::Access)
                    };
                }
                None => std::thread::sleep(Duration::from_millis(25)),
            }
        }
    })();
    drop(rx);
    if outcome.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let _ = pump.join();
    outcome
}
