//! Windows may keep a synchronous socket read pending after shutdown. Keep
//! network I/O separate from the writer so cancel always frees the partial file.
use std::{
    io::{self, Read},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::Duration,
};

pub(super) struct Body<'a> {
    cancel: &'a AtomicBool,
    chunks: Receiver<io::Result<Vec<u8>>>,
    recycle: SyncSender<Vec<u8>>,
    pending: io::Cursor<Vec<u8>>,
    eof: bool,
}

impl<'a> Body<'a> {
    pub(super) fn open(
        client: ureq::Agent,
        urls: Vec<String>,
        cancel: &'a AtomicBool,
    ) -> io::Result<Self> {
        // Two bounded, reusable buffers overlap the next read and hashing the
        // previous chunk. The reader never owns a path, file or UI state.
        let (send, chunks) = mpsc::sync_channel(2);
        let (recycle, buffers) = mpsc::sync_channel::<Vec<u8>>(2);
        thread::Builder::new()
            .name("model-download".into())
            .spawn(move || {
                // Open each member only once the previous one has reached EOF.
                // Only the final EOF is visible to the atomic installer.
                let Ok(mut buffer) = buffers.recv() else {
                    return;
                };
                for url in urls {
                    let response = match client.get(&url).call() {
                        Ok(response) => response,
                        Err(error) => {
                            let _ = send.send(Err(io::Error::other(error)));
                            return;
                        }
                    };
                    let mut reader = response.into_body().into_reader();
                    loop {
                        buffer.resize(64 * 1024, 0);
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(bytes) => buffer.truncate(bytes),
                            Err(error) => {
                                let _ = send.send(Err(error));
                                return;
                            }
                        }
                        if send.send(Ok(buffer)).is_err() {
                            return;
                        }
                        let Ok(next) = buffers.recv() else { return };
                        buffer = next;
                    }
                }
                let _ = send.send(Ok(Vec::new()));
            })?;
        let _ = recycle.send(Vec::new());
        let _ = recycle.send(Vec::new());
        Ok(Self {
            cancel,
            chunks,
            recycle,
            pending: io::Cursor::default(),
            eof: false,
        })
    }
}

impl Read for Body<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.eof || out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Err(io::Error::other("download cancelled"));
            }
            if self.pending.position() < self.pending.get_ref().len() as u64 {
                let read = self.pending.read(out)?;
                if self.pending.position() == self.pending.get_ref().len() as u64 {
                    let _ = self
                        .recycle
                        .send(std::mem::take(&mut self.pending).into_inner());
                }
                return Ok(read);
            }
            match self.chunks.recv_timeout(Duration::from_millis(40)) {
                Ok(chunk) => {
                    self.pending = io::Cursor::new(chunk?);
                    if self.pending.get_ref().is_empty() {
                        self.eof = true;
                        return Ok(0);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                Err(RecvTimeoutError::Timeout) => continue,
            }
        }
    }
}
