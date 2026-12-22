//! Native helper protocol. Poll this on the capture thread, never the UI thread.
pub mod query;
mod writer;
use crate::{Channel, Error, Kind, Result, pcm_from_le, sample};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
pub use writer::TrackWriter;

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub pids: Vec<u32>,
    pub mic: bool,
    pub mic_id: String,
}

impl Input {
    pub fn args(&self, meeting: bool) -> Vec<String> {
        let mic = !meeting || self.mic;
        let mode = if !meeting {
            "mic"
        } else if mic {
            "both"
        } else {
            "system"
        };
        let pids = if !meeting || self.pids.is_empty() {
            "0".into()
        } else {
            self.pids
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut args = vec!["record".into(), mode.into(), pids];
        if mic && !self.mic_id.is_empty() {
            args.push(self.mic_id.clone());
        }
        args
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    Ready,
    Audio {
        channel: Channel,
        at: f64,
        data: String,
    },
    Error {
        message: String,
    },
    Closed,
}

#[derive(Debug)]
pub struct Packet {
    pub channel: Channel,
    pub at: f64,
    pub pcm: Vec<i16>,
}

impl Packet {
    pub fn decode(channel: Channel, at: f64, data: &str) -> Result<Self> {
        let bytes = STANDARD.decode(data).map_err(|_| Error::Packet)?;
        Ok(Self {
            channel,
            at,
            pcm: pcm_from_le(&bytes)?,
        })
    }
}

#[derive(Debug)]
pub enum Event {
    Ready { has_mic: bool },
    Audio(Packet),
    SwitchFailed(String),
    Closed,
}

// Old Windows process loopback can flush buffered samples after we receive
// ready for the new device. Queue the new device until the old tail arrives.
#[derive(Default)]
struct Handover {
    active: Option<(usize, f64)>,
    tail: Option<(usize, f64, f64)>,
    queued: VecDeque<Packet>,
}

impl Handover {
    fn ready(&mut self, id: usize, now: f64) -> Option<usize> {
        let previous = self.active.replace((id, now));
        self.tail = previous.map(|(prev, offset)| (prev, offset, now));
        previous.map(|(prev, _)| prev)
    }

    fn receive(&mut self, id: usize, mut packet: Packet) -> Result<Option<Packet>> {
        if let Some((_, offset, until)) = self.tail.filter(|(prev, _, _)| *prev == id) {
            packet.at += offset;
            let keep = sample((until - packet.at).max(0.0))?;
            packet.pcm.truncate(keep);
            return Ok((!packet.pcm.is_empty()).then_some(packet));
        }
        if let Some((_, offset)) = self.active.filter(|(current, _)| *current == id) {
            packet.at += offset;
            if self.tail.is_none() {
                return Ok(Some(packet));
            }
            self.queued.push_back(packet);
        }
        Ok(None)
    }
}

pub(crate) fn command(path: &Path) -> Command {
    let command = Command::new(path);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    };
    command
}

struct Device {
    child: Child,
    mic: bool,
    deadline: Option<Instant>,
}

impl Device {
    fn stop(&mut self) {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"stop\n");
            self.deadline = Some(Instant::now() + Duration::from_secs(4));
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

type Incoming = (usize, Result<Message>);

pub struct Capture {
    path: PathBuf,
    kind: Kind,
    next: usize,
    devices: HashMap<usize, Device>,
    pending: Option<(usize, Instant)>,
    start: Option<Instant>,
    lanes: Handover,
    tx: SyncSender<Incoming>,
    rx: Receiver<Incoming>,
    stopped: bool,
}

impl Capture {
    pub fn start(path: &Path, kind: Kind, input: Input) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(128);
        let mut capture = Self {
            path: path.into(),
            kind,
            next: 0,
            devices: HashMap::new(),
            pending: None,
            start: None,
            lanes: Handover::default(),
            tx,
            rx,
            stopped: false,
        };
        capture.open(input)?;
        Ok(capture)
    }

    pub fn switch(&mut self, input: Input) -> Result<()> {
        if self.stopped
            || self.pending.is_some()
            || self.lanes.tail.is_some()
            || self.kind == Kind::Dictation
            || (self.kind == Kind::Note && !input.mic)
        {
            return Err(Error::Unavailable);
        }
        self.open(input)
    }

    fn open(&mut self, input: Input) -> Result<()> {
        let id = self.next;
        self.next += 1;
        let mut child = command(&self.path)
            .args(input.args(self.kind == Kind::Meeting))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().expect("piped stdout");
        let tx = self.tx.clone();
        let device = Device {
            child,
            mic: input.mic || self.kind != Kind::Meeting,
            deadline: None,
        };
        thread::Builder::new()
            .name("capture-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let message = line
                        .map_err(Error::Io)
                        .and_then(|line| serde_json::from_str(&line).map_err(|_| Error::Packet));
                    if tx.send((id, message)).is_err() {
                        return;
                    }
                }
                let _ = tx.send((id, Ok(Message::Closed)));
            })?;
        self.devices.insert(id, device);
        self.pending = Some((id, Instant::now() + Duration::from_secs(8)));
        Ok(())
    }

    pub fn elapsed(&self) -> f64 {
        self.elapsed_at(Instant::now())
    }

    /// Pause commands use the same origin as the helper's packet offsets.
    pub fn elapsed_at(&self, at: Instant) -> f64 {
        self.start.map_or(0.0, |t| {
            at.saturating_duration_since(t).as_secs_f64() * 1000.0
        })
    }

    pub fn switching(&self) -> bool {
        self.pending.is_some()
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        self.pending = None;
        for device in self.devices.values_mut() {
            device.stop();
        }
    }

    fn failure(&mut self, id: usize, err: Error) -> Result<Option<Event>> {
        if self.pending.is_some_and(|(next, _)| next == id) {
            self.pending = None;
            if let Some(device) = self.devices.get_mut(&id) {
                device.stop();
            }
            if self.lanes.active.is_some() {
                return Ok(Some(Event::SwitchFailed(err.to_string())));
            }
        } else if self.stopped || self.lanes.active.is_none_or(|(current, _)| current != id) {
            return Ok(None);
        }
        self.stop();
        Err(err)
    }

    /// Keep polling after stop until Closed to drain in-flight audio.
    pub fn poll(&mut self, wait: Duration) -> Result<Option<Event>> {
        let now = Instant::now();
        for device in self.devices.values_mut() {
            if device.deadline.is_some_and(|deadline| now >= deadline) {
                let _ = device.child.kill();
                device.deadline = None;
            }
        }
        if let Some((id, deadline)) = self.pending
            && now >= deadline
        {
            return self.failure(id, Error::Timeout);
        }
        if self
            .lanes
            .tail
            .is_some_and(|(_, _, until)| self.elapsed() >= until + 250.0)
        {
            self.lanes.tail = None;
        }
        if self.lanes.tail.is_none() {
            if let Some(packet) = self.lanes.queued.pop_front() {
                return Ok(Some(Event::Audio(packet)));
            }
            if self.stopped && self.lanes.active.is_none() {
                return Ok(Some(Event::Closed));
            }
        }
        let Ok((id, msg)) = self.rx.recv_timeout(wait.min(Duration::from_millis(100))) else {
            return Ok(None);
        };
        match msg {
            Ok(Message::Ready) if self.pending.is_some_and(|(next, _)| id == next) => {
                self.pending = None;
                let now = self.start.map_or(0.0, |_| self.elapsed());
                self.start.get_or_insert_with(Instant::now);
                if let Some(previous) = self.lanes.ready(id, now) {
                    self.devices
                        .get_mut(&previous)
                        .expect("active device")
                        .stop();
                }
                Ok(Some(Event::Ready {
                    has_mic: self.devices[&id].mic,
                }))
            }
            Ok(Message::Ready) => Ok(None),
            Ok(Message::Audio { channel, at, data }) => {
                match Packet::decode(channel, at, &data)
                    .and_then(|packet| self.lanes.receive(id, packet))
                {
                    Ok(packet) => Ok(packet.map(Event::Audio)),
                    Err(err) => self.failure(id, err),
                }
            }
            Ok(Message::Error { message }) => self.failure(id, Error::Device(message)),
            Err(err) => self.failure(id, err),
            Ok(Message::Closed) => {
                self.devices.remove(&id);
                if self.lanes.tail.is_some_and(|(prev, _, _)| id == prev) {
                    self.lanes.tail = None;
                }
                if self.lanes.active.is_some_and(|(current, _)| current == id) {
                    self.lanes.active = None;
                    self.stop();
                    return Ok(None);
                }
                self.failure(id, Error::Device("Could not open the audio source.".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handover_drains_late_samples_and_discards_overlap_before_queued_audio() {
        let packet = |at, value| Packet {
            channel: Channel::System,
            at,
            pcm: vec![value; 320],
        };
        let mut h = Handover::default();
        h.ready(0, 0.0);
        h.ready(1, 40.0);
        assert!(h.receive(1, packet(0.0, 3)).unwrap().is_none());
        let late = h.receive(0, packet(25.0, 2)).unwrap().unwrap();
        assert_eq!(late.pcm, vec![2; 240]);
        assert!(h.receive(0, packet(40.0, 8)).unwrap().is_none());
        let next = h.queued.pop_front().unwrap();
        assert_eq!(next.at, 40.0);
        assert_eq!(next.pcm, vec![3; 320]);
    }
}
