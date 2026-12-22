//! One-shot queries to the capture helper, separate from a recording stream.
use super::command;
use crate::{Error, Result};
use serde::Deserialize;
use std::{
    io::Read,
    path::Path,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Application {
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Access {
    pub mic: String,
    pub system: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub mic: bool,
    pub system: bool,
    #[serde(default)]
    pub mic_signal: bool,
    #[serde(default)]
    pub system_signal: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Source {
    Mic,
    System,
    Both,
}

fn parse<T: serde::de::DeserializeOwned>(data: &[u8], expected: &str) -> Result<T> {
    let mut error = None;
    for line in data.split(|&v| v == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let item: serde_json::Value = serde_json::from_slice(line).map_err(|_| Error::Packet)?;
        if item["type"] == expected {
            return serde_json::from_value(item).map_err(|_| Error::Packet);
        }
        if item["type"] == "error" && error.is_none() {
            error = item["message"]
                .as_str()
                .map(|message| Error::Device(message.into()));
        }
    }
    Err(error.unwrap_or(Error::Packet))
}

fn query<T: serde::de::DeserializeOwned>(path: &Path, args: &[&str], expected: &str) -> Result<T> {
    let timeout = match args[0] {
        "request" => Duration::from_secs(120),
        "access" => Duration::from_millis(3500),
        _ => Duration::from_secs(12),
    };
    let mut child = command(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().expect("piped stdout");
    const MAX_REPLY: usize = 1024 * 1024;
    let mut data = Vec::new();
    thread::scope(|scope| {
        let reader = scope.spawn(|| stdout.take((MAX_REPLY + 1) as u64).read_to_end(&mut data));
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
                other => {
                    let _ = child.kill();
                    let _ = child.wait();
                    other?;
                    return Err(Error::Timeout);
                }
            }
        }
        reader.join().map_err(|_| Error::Packet)??;
        Ok(())
    })?;
    if data.len() > MAX_REPLY {
        return Err(Error::Packet);
    }
    // A nonzero exit can still deliver a useful partial probe.
    parse(&data, expected)
}

pub fn applications(helper: &Path) -> Result<Vec<Application>> {
    #[derive(Deserialize)]
    struct Apps {
        apps: Vec<Application>,
    }
    Ok(query::<Apps>(helper, &["list"], "apps")?.apps)
}

pub fn microphones(helper: &Path) -> Result<Vec<Microphone>> {
    #[derive(Deserialize)]
    struct Devices {
        devices: Vec<Microphone>,
    }
    Ok(query::<Devices>(helper, &["microphones"], "microphones")?.devices)
}

/// Probe only on explicit request. Receiving buffers and detecting an audible
/// signal are different states, particularly for idle loopback devices.
pub fn probe(helper: &Path, source: Source, device: &str) -> Result<Probe> {
    let mode = match source {
        Source::Mic => "mic",
        Source::System => "system",
        Source::Both => "both",
    };
    let mut args = vec!["probe", mode, "0"];
    if !device.is_empty() {
        args.push(device);
    }
    let mut observed: Probe = query(helper, &args, "probe")?;
    observed.mic_signal &= observed.mic;
    observed.system_signal &= observed.system;
    Ok(observed)
}

#[cfg(target_os = "macos")]
pub fn access(helper: &Path) -> Result<Access> {
    query(helper, &["access"], "access")
}

#[cfg(target_os = "macos")]
pub fn request_system(helper: &Path) -> Result<bool> {
    Ok(query::<Probe>(helper, &["request", "system", "0"], "probe")?.system)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_probe_survives_an_error_from_the_other_input() {
        let text = br#"{"type":"error","message":"Unavailable microphone"}
{"type":"probe","mic":false,"system":true,"micSignal":false,"systemSignal":false}"#;
        let result: Probe = parse(text, "probe").unwrap();
        assert!(result.system && !result.system_signal && !result.mic);
        let err = parse::<Access>(text, "access").unwrap_err();
        assert_eq!(err.to_string(), "Unavailable microphone");
    }
}
