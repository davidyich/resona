//! Stream the first audio track through the bundled FFmpeg. File paths and
//! decoder diagnostics never become user-visible error messages.
use crate::{Channel, Error, Result, Timeline, Track, capture::command, pcm_from_le};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Imported {
    pub duration: f64,
    pub incomplete_audio: bool,
}

#[derive(Default)]
struct Diagnostics {
    tail: String,
    damaged: bool,
}

impl Diagnostics {
    fn append(&mut self, data: &[u8]) {
        self.tail
            .push_str(&String::from_utf8_lossy(data).to_ascii_lowercase());
        self.damaged |= [
            "error parsing",
            "error decoding",
            "error submitting",
            "corrupt",
            "file ended prematurely",
            "truncating packet",
        ]
        .iter()
        .any(|s| self.tail.contains(s))
            || self.tail.split(['\r', '\n']).any(|s| {
                s.split_once("invalid ")
                    .is_some_and(|(_, rest)| rest.contains("packet"))
            });
        if self.tail.len() > 4096 {
            self.tail
                .drain(..self.tail.ceil_char_boundary(self.tail.len() - 4096));
        }
    }

    fn failure(&self, code: Option<i32>) -> Error {
        let has = |hints: &[&str]| hints.iter().any(|s| self.tail.contains(s));
        let message = if has(&["matches no streams", "does not contain any stream"]) {
            "This file has no audio track."
        } else if has(&[
            "permission denied",
            "operation not permitted",
            "no such file",
        ]) {
            "Cannot open the file. Check read permissions."
        } else if has(&["unknown decoder", "unsupported codec", "not implemented"])
            || (self.tail.contains("decoder ") && self.tail.contains("not found"))
        {
            "Unsupported audio codec. Export the recording as WAV or FLAC."
        } else if has(&["ebml header", "invalid data found", "moov atom not found"]) {
            "The file header is invalid. Choose the full recording from the beginning."
        } else {
            return Error::Device(format!(
                "Could not decode audio (FFmpeg {})",
                code.map(|n| n.to_string()).unwrap_or_else(|| "–".into())
            ));
        };
        Error::Device(message.into())
    }
}

#[derive(Default)]
struct PcmStream {
    tail: Option<u8>,
    timeline: Timeline,
}

impl PcmStream {
    fn add(
        &mut self,
        mut bytes: Vec<u8>,
        commit: &mut impl FnMut(&Track, &[u8]) -> Result<()>,
    ) -> Result<()> {
        if let Some(first) = self.tail.take() {
            bytes.insert(0, first);
        }
        if !bytes.len().is_multiple_of(2) {
            self.tail = bytes.pop();
        }
        let pcm = pcm_from_le(&bytes)?;
        for chunk in self
            .timeline
            .add(Channel::System, self.timeline.duration(), &pcm)?
        {
            chunk.save(&mut *commit)?;
        }
        Ok(())
    }
}

/// Run on a worker. The commit callback saves each completed FLAC followed
/// by its track metadata. Previously committed chunks survive decoder errors.
pub fn ingest(
    ffmpeg: &Path,
    file: &Path,
    cancel: &AtomicBool,
    commit: impl FnMut(&Track, &[u8]) -> Result<()>,
) -> Result<Imported> {
    let mut ffmpeg = command(ffmpeg);
    configure(&mut ffmpeg, file);
    decode(&mut ffmpeg, cancel, Duration::from_secs(120), commit)
}

fn configure(cmd: &mut Command, file: &Path) {
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-fflags",
        "+discardcorrupt+genpts",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ])
    .arg(file)
    .args([
        "-map",
        "0:a:0",
        "-vn",
        "-af",
        "asetpts=N/SR/TB",
        "-f",
        "s16le",
        "-ar",
        "16000",
        "-ac",
        "1",
        "pipe:1",
    ]);
}

fn decode(
    cmd: &mut Command,
    cancel: &AtomicBool,
    idle: Duration,
    mut commit: impl FnMut(&Track, &[u8]) -> Result<()>,
) -> Result<Imported> {
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(Error::Canceled)
        } else {
            Ok(())
        }
    };
    let mut commit = |track: &Track, bytes: &[u8]| {
        check()?;
        commit(track, bytes)
    };
    check()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut pcm = PcmStream::default();
    let mut log = Diagnostics::default();
    let status = thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(4);
        scope.spawn(move || {
            loop {
                let mut bytes = vec![0; 32768];
                match stdout.read(&mut bytes) {
                    Ok(0) => break,
                    Ok(n) => {
                        bytes.truncate(n);
                        if tx.send(Ok(bytes)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err));
                        break;
                    }
                }
            }
        });
        scope.spawn(|| {
            let mut buffer = [0; 2048];
            while let Ok(n) = stderr.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                log.append(&buffer[..n]);
            }
        });
        let result = (|| {
            let mut last = Instant::now();
            let interval = Duration::from_millis(50);
            loop {
                check()?;
                if last.elapsed() > idle {
                    return Err(Error::Device(
                        "The decoder stopped responding. Retry the import.".into(),
                    ));
                }
                match rx.recv_timeout(interval) {
                    Ok(chunk) => {
                        pcm.add(chunk?, &mut commit)?;
                        last = Instant::now();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        if let Some(status) = child.try_wait()? {
                            return Ok(status);
                        }
                        thread::sleep(interval);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        })();
        drop(rx);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    })?;
    check()?;
    if pcm.tail.is_some() {
        return Err(Error::Packet);
    }
    let duration = pcm.timeline.duration();
    if duration == 0.0 || (!status.success() && (!log.damaged || status.code().is_none())) {
        return Err(log.failure(status.code()));
    }
    for chunk in pcm.timeline.finish() {
        chunk.save(&mut commit)?;
    }
    Ok(Imported {
        duration,
        incomplete_audio: log.damaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_fixture() {
        if std::env::var_os("RESONA_AUDIO_STALLED_FIXTURE").is_some() {
            thread::sleep(Duration::from_secs(10));
        }
    }

    #[test]
    fn cancel_and_idle_timeout_reap_a_stalled_decoder_without_pcm() {
        for abort in [false, true] {
            let mut stalled = command(&std::env::current_exe().unwrap());
            stalled
                .args(["--exact", "import::tests::decoder_fixture", "--quiet"])
                .env("RESONA_AUDIO_STALLED_FIXTURE", "1");
            let flag = AtomicBool::new(false);
            let started = Instant::now();
            let result = thread::scope(|scope| {
                if abort {
                    scope.spawn(|| {
                        thread::sleep(Duration::from_millis(130));
                        flag.store(true, Ordering::SeqCst);
                    });
                }
                let deadline = Duration::from_millis(if abort { 3000 } else { 240 });
                decode(&mut stalled, &flag, deadline, |_, _| {
                    panic!("unexpected audio")
                })
            });
            assert!(started.elapsed() < Duration::from_secs(2));
            if abort {
                assert!(matches!(result, Err(Error::Canceled)));
            } else {
                assert!(
                    matches!(result,Err(Error::Device(ref e)) if e.contains("stopped responding"))
                );
            }
        }
    }
    #[test]
    fn packet_warning_requires_the_invalid_packet_diagnostic() {
        let mut log = Diagnostics::default();
        log.append(b"packet has invalid timestamp\rpacket size=42\n");
        assert!(!log.damaged);
        log.append(b"Invalid size of pa");
        log.append(b"cket");
        assert!(log.damaged);
    }

    #[test]
    fn split_samples_are_restored_and_decoder_errors_survive_log_rotation() {
        let mut pcm = PcmStream::default();
        for bytes in [vec![1], vec![2, 3], vec![4]] {
            pcm.add(bytes, &mut |_, _| unreachable!()).unwrap();
        }
        assert_eq!(pcm.timeline.finish()[0].pcm, [513, 1027]);
        let mut log = Diagnostics::default();
        log.append(b"error de");
        log.append(b"coding packet");
        log.append(&[b'.'; 8192]);
        assert!(log.damaged);
        assert!(log.tail.len() <= 4096);
    }
}
