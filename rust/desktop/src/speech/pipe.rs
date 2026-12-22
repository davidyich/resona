//! Short, bounded frames over anonymous pipes. Child arguments contain only
//! the mode switch, never a library path, API key, audio or transcript.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    io::{self, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
};

pub(crate) const FRAME_LIMIT: usize = 16 * 1024 * 1024;

pub(crate) fn frame(write: &mut impl Write, body: &[u8]) -> Result<()> {
    ensure!(
        !body.is_empty() && body.len() <= FRAME_LIMIT,
        "Invalid speech frame length"
    );
    write.write_all(&(body.len() as u32).to_le_bytes())?;
    write.write_all(body)?;
    write.flush()?;
    Ok(())
}

pub(crate) fn read(input: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix)?;
    let len = u32::from_le_bytes(prefix) as usize;
    ensure!(len > 0 && len <= max, "Invalid speech frame");
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn emit(value: Value) -> Result<()> {
    frame(&mut io::stdout().lock(), &serde_json::to_vec(&value)?)
}

pub(crate) struct Pipe {
    pub child: Arc<Mutex<Child>>,
    pub sender: ChildStdin,
    pub receiver: BufReader<ChildStdout>,
}

impl Pipe {
    pub fn start(exe: &Path, arg: &str) -> Result<Self> {
        let mut cmd = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .arg(arg)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let sender = child.stdin.take().context("Missing speech input")?;
        let receiver = BufReader::new(child.stdout.take().context("Missing speech output")?);
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            sender,
            receiver,
        })
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
