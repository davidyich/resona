//! The native keys helper owns the foreground field and clipboard snapshot.
//! Only opaque target numbers and configured shortcut events cross this pipe.
use crate::{Error, Issue, PLATFORM, Result};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn command(path: &Path) -> Result<Command> {
    if !path.is_absolute() || !path.symlink_metadata()?.is_file() {
        return Err(Error::Helper);
    }
    let mut cmd = Command::new(path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}

fn finish(child: &mut Child, timeout: Duration) -> Option<i32> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub fn probe_issue(text: &str, status: Option<i32>) -> Option<Issue> {
    match (status, text.trim()) {
        (Some(0), "ready") => None,
        (Some(2), "denied accessibility") => Some(Issue::Accessibility),
        (Some(2), "denied input") => Some(Issue::Input),
        _ => Some(Issue::Failed),
    }
}

/// Perform explicitly on a worker following the user's permissions check.
/// A request may show a macOS permission prompt. Never run as an inventory check.
pub fn probe(path: &Path, request: bool) -> Option<Issue> {
    let run = || -> Result<Option<Issue>> {
        let mut child = command(path)?
            .arg(if request { "--request" } else { "--probe" })
            .spawn()?;
        drop(child.stdin.take());
        let status = finish(&mut child, Duration::from_millis(3500));
        let output = child.wait_with_output()?;
        Ok(probe_issue(
            &String::from_utf8_lossy(&output.stdout),
            status,
        ))
    };
    run().unwrap_or(Some(Issue::Failed))
}

type Message = (Zeroizing<String>, bool);
pub(super) struct Worker {
    child: Option<Child>,
    tx: Option<SyncSender<Message>>,
    pub rx: Receiver<String>,
    pub generation: u64,
    busy: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl Worker {
    fn channels() -> (Self, SyncSender<String>, Receiver<Message>) {
        let (events, rx) = mpsc::sync_channel(64);
        let (tx, commands) = mpsc::sync_channel(16);
        let worker = Self {
            child: None,
            tx: Some(tx),
            rx,
            generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
            busy: Arc::default(),
            stopped: Arc::default(),
        };
        (worker, events, commands)
    }

    pub fn spawn(path: &Path) -> Result<Self> {
        let (mut worker, events, commands) = Self::channels();
        let mut child = command(path)?.args(PLATFORM.capture_args()).spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        worker.child = Some(child);
        let busy = Arc::clone(&worker.busy);
        let stopped = Arc::clone(&worker.stopped);
        thread::Builder::new()
            .name("dictation-commands".into())
            .spawn(move || {
                for (line, insertion) in commands {
                    if stopped.load(Ordering::Acquire) || input.write_all(line.as_bytes()).is_err()
                    {
                        break;
                    }
                    if insertion {
                        busy.store(false, Ordering::Release);
                    }
                }
            })?;
        thread::Builder::new()
            .name("dictation-events".into())
            .spawn(move || {
                for line in BufReader::new(output)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    if events.send(line).is_err() {
                        break;
                    }
                }
            })?;
        Ok(worker)
    }

    #[cfg(test)]
    pub fn simulated() -> (Self, SyncSender<String>, Receiver<Message>) {
        Self::channels()
    }

    /// Keep a full pipe off the UI thread, and never enqueue a second paste
    /// behind a paste waiting for a slow or suspended target application.
    pub fn send(&self, line: Zeroizing<String>, insertion: bool) -> Result<()> {
        if insertion && self.busy.swap(true, Ordering::AcqRel) {
            return Err(Error::Miss);
        }
        let ok = self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send((line, insertion)).is_ok());
        if !ok {
            if insertion {
                self.busy.store(false, Ordering::Release);
                return Err(Error::Miss);
            }
            return Err(Error::Helper);
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        drop(self.tx.take());
        if let Some(mut child) = self.child.take() {
            // EOF lets the OS helper restore the user's clipboard. Keep the
            // shutdown watchdog off the UI thread.
            thread::spawn(move || {
                finish(&mut child, Duration::from_millis(1500));
            });
        }
    }
}
