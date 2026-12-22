use crate::{runtime, valid_endpoint};
use serde::Deserialize;
use serde_json::json;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Data { stdout: String, error: bool },
    Usage,
    Unavailable,
}

/// The desktop creates the directories, the client only reads the endpoint.
/// A local build must never fall back to a running installed copy.
pub fn default_profile_root(
    mac: bool,
    installed: bool,
) -> (Option<&'static str>, &'static [&'static str]) {
    match (mac, installed) {
        (false, false) => (Some("LOCALAPPDATA"), &["Resona GPUI Sandbox"]),
        (false, true) => (Some("APPDATA"), &["Resona GPUI"]),
        (true, false) => (
            Some("HOME"),
            &["Library", "Application Support", "Resona GPUI Sandbox"],
        ),
        (true, true) => (
            Some("HOME"),
            &["Library", "Application Support", "Resona GPUI"],
        ),
    }
}

fn profile() -> Option<PathBuf> {
    let var = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = var("RESONA_PROFILE") {
        return Some(path);
    }
    let (variable, parents) =
        default_profile_root(cfg!(target_os = "macos"), cfg!(feature = "installed"));
    let mut base = match variable {
        Some(key) => var(key).filter(|dir| dir.is_absolute() && dir.parent().is_some())?,
        None => PathBuf::new(),
    };
    base.extend(parents);
    Some(base.join(if cfg!(feature = "test-channel") {
        "Resona Test"
    } else {
        "Resona"
    }))
}

pub fn run(args: &[String]) -> Outcome {
    run_in(profile().as_deref(), args)
}

pub fn run_in(profile: Option<&Path>, args: &[String]) -> Outcome {
    let [op, value, rest @ ..] = args else {
        return Outcome::Usage;
    };
    let count = rest.first().filter(|v| !v.is_empty());
    if !matches!(op.as_str(), "search" | "get")
        || value.is_empty()
        || count.is_some_and(|s| !s.bytes().all(|c| c.is_ascii_digit()))
    {
        return Outcome::Usage;
    }
    let Some(profile) = profile else {
        return Outcome::Unavailable;
    };
    let mut request = json!({"op":op,"value":value});
    if let Some(v) = count {
        request[if op == "get" { "offset" } else { "limit" }] = json!(v.parse::<f64>().ok());
    }
    exchange(profile, request).unwrap_or(Outcome::Unavailable)
}

fn exchange(profile: &Path, mut request: serde_json::Value) -> io::Result<Outcome> {
    let file = profile.join("agent.json");
    let info = fs::symlink_metadata(&file)?;
    if !info.is_file() || info.len() > 4096 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Validate the local address before connecting. Authentication belongs to
    // the server: a stale or missing token must return B3's refusal on stdout.
    #[derive(Deserialize)]
    struct Address {
        path: String,
        #[serde(default)]
        token: serde_json::Value,
    }
    let endpoint: Address = serde_json::from_slice(&fs::read(file)?)?;
    if !valid_endpoint(&endpoint.path) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    request["auth"] = endpoint.token;
    let mut payload = serde_json::to_vec(&request)?;
    payload.push(b'\n');
    let stdout = runtime()?.block_on(async {
        timeout(Duration::from_secs(10), async {
            #[cfg(windows)]
            let mut socket =
                tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint.path)?;
            #[cfg(unix)]
            let mut socket = tokio::net::UnixStream::connect(endpoint.path).await?;
            socket.write_all(&payload).await?;
            let mut data = String::new();
            socket.read_to_string(&mut data).await?;
            Ok::<_, io::Error>(data)
        })
        .await?
    })?;
    #[derive(Deserialize)]
    struct Status {
        error: Option<String>,
    }
    let status: Status = serde_json::from_str(&stdout)?;
    Ok(Outcome::Data {
        stdout,
        error: status.error.is_some_and(|s| !s.is_empty()),
    })
}
