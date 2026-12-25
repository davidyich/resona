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

/// Output format reported for the paired Windows communications endpoint.
/// This is a capability hint, never a request to change the recording device.
#[derive(Debug, Default, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Playback {
    #[default]
    Separate,
    Stereo,
    Limited,
    Unknown,
}

#[derive(Debug, Default, Deserialize, Clone, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    #[serde(default, rename = "isDefault")]
    pub is_default: bool,
    #[serde(default)]
    pub playback: Playback,
}

impl Microphone {
    pub fn has_alternative(devices: &[Self]) -> bool {
        devices
            .iter()
            .any(|m| m.playback == Playback::Separate && !m.id.is_empty())
    }

    pub fn playback_risk(devices: &[Self], id: &str) -> Option<Playback> {
        let input = devices.iter().find(|m| {
            if id.is_empty() {
                m.is_default
            } else {
                m.id == id
            }
        })?;
        match input.playback {
            Playback::Limited | Playback::Unknown => Some(input.playback),
            Playback::Separate | Playback::Stereo => None,
        }
    }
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

    #[test]
    fn playback_advice_never_substitutes_an_input_or_infers_capability_from_a_name() {
        let mut devices: Vec<Microphone> = serde_json::from_str(
            r#"[
            {"id":"az","name":"Technics EAH-AZ100","isDefault":true,"playback":"limited"},
            {"id":"usb","name":"USB","playback":"separate"},
            {"id":"le","name":"Technics EAH-AZ100","playback":"stereo"},
            {"id":"old","name":"Legacy"}
        ]"#,
        )
        .unwrap();
        for (id, risk) in [
            ("", Some(Playback::Limited)),
            ("az", Some(Playback::Limited)),
            ("le", None),
            ("old", None),
            ("usb", None),
            ("missing", None),
        ] {
            assert_eq!(Microphone::playback_risk(&devices, id), risk);
            let mut input = super::super::Input {
                mic: true,
                mic_id: id.into(),
                pids: vec![87],
            };
            for meeting in [true, false] {
                let args = input.args(meeting);
                assert_eq!(
                    args.get(3).map(String::as_str),
                    (!id.is_empty()).then_some(id)
                );
                assert_eq!(args[1], if meeting { "both" } else { "mic" });
            }
            input.mic = false;
            assert_eq!(input.args(true), ["record", "system", "87"]);
        }
        devices.truncate(1);
        devices[0].playback = Playback::Unknown;
        assert_eq!(
            Microphone::playback_risk(&devices, "az"),
            Some(Playback::Unknown)
        );
        devices[0].is_default = false;
        assert_eq!(Microphone::playback_risk(&devices, ""), None);
        assert_eq!(Microphone::playback_risk(&[], "az"), None);
    }
}
