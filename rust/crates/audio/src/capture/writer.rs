use crate::{Chunk, Completion, Error, Result, Track};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{self, SyncSender},
};
use std::thread::{self, JoinHandle};

const MAX_PENDING: usize = 8;

/// Keep the helper pipe responsive while a single writer encodes and persists
/// chunks in order. Never enqueue unbounded PCM or block capture on the disk.
pub struct TrackWriter {
    tx: Option<SyncSender<Chunk>>,
    worker: Option<JoinHandle<Result<()>>>,
    pending: Arc<AtomicUsize>,
    discard: Arc<AtomicBool>,
    overloaded: bool,
}

impl TrackWriter {
    /// commit must persist the FLAC before appending its Track to the entry.
    pub fn new(
        mut commit: impl FnMut(&Track, &[u8]) -> Result<()> + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Chunk>(MAX_PENDING);
        let pending = Arc::new(AtomicUsize::new(0));
        let discard = Arc::new(AtomicBool::new(false));
        let count = Arc::clone(&pending);
        let canceled = Arc::clone(&discard);
        let worker = thread::Builder::new()
            .name("recording-writer".into())
            .spawn(move || {
                for chunk in rx {
                    if canceled.load(Ordering::Acquire) {
                        break;
                    }
                    chunk.save(&mut commit)?;
                    count.fetch_sub(1, Ordering::Release);
                }
                Ok(())
            })?;
        Ok(Self {
            tx: Some(tx),
            worker: Some(worker),
            pending,
            discard,
            overloaded: false,
        })
    }

    fn close(&mut self) -> Result<()> {
        self.tx.take();
        self.worker
            .take()
            .ok_or(Error::Unavailable)?
            .join()
            .map_err(|_| Error::Encoder)?
    }

    pub fn check(&mut self) -> Result<()> {
        if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            self.close()?;
            return Err(Error::Unavailable);
        }
        if self.overloaded {
            return Err(Error::Overloaded);
        }
        Ok(())
    }

    pub fn push(&mut self, chunk: Chunk) -> Result<()> {
        self.check()?;
        // Count the chunk being encoded too, not just ones in the channel.
        if self.pending.load(Ordering::Acquire) >= MAX_PENDING {
            self.overloaded = true;
            return Err(Error::Overloaded);
        }
        self.pending.fetch_add(1, Ordering::Release);
        if self
            .tx
            .as_ref()
            .ok_or(Error::Unavailable)?
            .send(chunk)
            .is_err()
        {
            self.close()?;
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    /// The caller can remove already-committed files after this returns.
    pub fn discard(mut self) -> Result<()> {
        self.discard.store(true, Ordering::Release);
        self.close()
    }

    /// The capture device is closed, so waiting for the final partial chunks
    /// is safe. Report an interrupted source only after saving its tail.
    pub fn finish(mut self, completion: Completion) -> Result<f64> {
        if !self.overloaded {
            for chunk in completion.chunks {
                self.pending.fetch_add(1, Ordering::Release);
                if self
                    .tx
                    .as_ref()
                    .ok_or(Error::Unavailable)?
                    .send(chunk)
                    .is_err()
                {
                    break;
                }
            }
        }
        self.close()?;
        if self.overloaded {
            return Err(Error::Overloaded);
        }
        completion.status?;
        Ok(completion.duration)
    }
}

impl Drop for TrackWriter {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Channel, Kind, Recorder, Timeline};

    #[test]
    fn slow_storage_stops_before_a_ninth_chunk_and_drains_previous_commits() {
        let (resume, wait) = mpsc::channel();
        let (send, saved) = mpsc::channel();
        let mut writer = TrackWriter::new(move |track, _| {
            if track.start == 0.0 {
                wait.recv().unwrap();
            }
            send.send(track.name.clone()).unwrap();
            Ok(())
        })
        .unwrap();
        let mut timeline = Timeline::default();
        for index in 0..=8 {
            timeline
                .add(Channel::Mic, index as f64 * 20.0, &[100; 320])
                .unwrap();
            let result = writer.push(timeline.finish().pop().unwrap());
            if index < 8 {
                result.unwrap();
            } else {
                assert!(matches!(result, Err(Error::Overloaded)));
            }
        }
        resume.send(()).unwrap();
        assert!(matches!(
            writer.finish(Recorder::new(Kind::Note, true).finish(true)),
            Err(Error::Overloaded)
        ));
        let names: Vec<_> = saved.into_iter().collect();
        assert_eq!(names.len(), 8);
        assert_eq!(names.last().unwrap(), "mic-000007.flac");
    }

    #[test]
    fn commit_failure_prevents_later_track_metadata_and_surfaces_the_original_error() {
        let mut recorder = Recorder::new(Kind::Meeting, true);
        for channel in [Channel::Mic, Channel::System] {
            recorder.push(channel, 0.0, &[1; 320]).unwrap();
        }
        let writer = TrackWriter::new(|track, _| {
            assert_eq!(track.channel, Channel::Mic);
            Err(Error::Storage("disk full".into()))
        })
        .unwrap();
        assert!(
            matches!(writer.finish(recorder.finish(true)),Err(Error::Storage(s)) if s=="disk full")
        );
    }
}
