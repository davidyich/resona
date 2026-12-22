//! Shared by the application and the benchmark. A failed optional
//! allocation must never discard already loaded decoders or split a batch.
use super::{BATCH, Backend, Cut, Device, ModelId, Result, Session, Span, SpeechError, check};
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_secs(2);
// Reserve headroom for other applications and temporary buffers before
// admitting additional sessions. A single decoder still processes low-memory
// jobs without changing the model, diarization backend or audio boundaries.
const GPU_RESERVE: u64 = 2 << 30;
const SESSION_BUDGET: u64 = 2 << 30;

#[derive(Clone, Copy)]
struct Budget {
    reserve: u64,
    per_model: u64,
}

impl Budget {
    const STANDARD: Self = Self {
        reserve: GPU_RESERVE,
        per_model: SESSION_BUDGET,
    };

    fn new(model: ModelId, device: &Device) -> Self {
        if model == ModelId::Gigaam4 && device.dedicated && device.kind.eq_ignore_ascii_case("cuda")
        {
            // The first CUDA context is already resident when the model
            // reports free memory. Extra Q8 decoders share that context.
            Self {
                reserve: (device.free / 4).clamp(512 << 20, GPU_RESERVE),
                per_model: 352 << 20,
            }
        } else {
            Self::STANDARD
        }
    }

    fn after_batch(self, active: usize, limit: usize, free: Option<u64>) -> usize {
        match free {
            Some(free) if free >= self.reserve + self.per_model => (active + 1).min(limit),
            Some(free) if free >= self.reserve => active,
            _ => 1,
        }
    }
}

fn parallel_limit(device: &Device, cores: usize) -> usize {
    let bound = if device.dedicated {
        cores / 2
    } else if device.gpu {
        1
    } else {
        cores / 8
    };
    // Rust workers are independent of libuv's four-thread queue. Keep two
    // waves of decoders per batch, subject to the live memory budget.
    let limit = if device.dedicated && device.kind.eq_ignore_ascii_case("cuda") {
        BATCH / 2
    } else {
        4
    };
    bound.clamp(1, limit)
}

fn capacity(device: &Device, cores: usize, budget: Budget) -> usize {
    let spare = if device.dedicated {
        device.free.saturating_sub(budget.reserve)
    } else {
        device.free
    };
    ((spare / budget.per_model) as usize).clamp(1, parallel_limit(device, cores))
}

pub(super) fn constrained(device: &Device) -> bool {
    device.free < GPU_RESERVE + SESSION_BUDGET
}

pub(super) trait Lane: Send {
    fn device(&self) -> &Device;
    fn current_free(&self) -> Option<u64>;
    fn timings(&self) -> (f64, f64);
}

impl Lane for Session<'_> {
    fn device(&self) -> &Device {
        self.device()
    }
    fn current_free(&self) -> Option<u64> {
        self.available_memory().ok()
    }
    fn timings(&self) -> (f64, f64) {
        (self.encode_ms, self.decode_ms)
    }
}

pub(super) struct Pool<S> {
    sessions: Vec<S>,
    backend: Option<Backend>,
    cores: usize,
    capacity: usize,
    max_sessions: usize,
    budget: Budget,
    last_check: Instant,
    successful: (f64, f64),
}

impl<S: Lane> Pool<S> {
    pub(super) fn new(cores: usize) -> Self {
        Self {
            sessions: Vec::new(),
            backend: None,
            cores,
            capacity: 1,
            max_sessions: 1,
            budget: Budget::STANDARD,
            last_check: Instant::now(),
            successful: (0., 0.),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.sessions.len()
    }

    pub(super) fn first(&self) -> Option<&S> {
        self.sessions.first()
    }

    pub(super) fn timings(&self) -> (f64, f64) {
        self.successful
    }

    fn active_timings(&self) -> (f64, f64) {
        self.sessions.iter().fold((0., 0.), |(e, d), session| {
            let (encode, decode) = session.timings();
            (e + encode, d + decode)
        })
    }

    // Always retain one working decoder. A severe drop or an unreadable
    // counter locks the pool to that decoder until the end of this job.
    fn check_budget(&mut self, periodic: bool) {
        let active = self.len();
        let free = self.sessions[0].current_free();
        if free.is_none_or(|n| n < self.budget.reserve) {
            self.capacity = 1;
            self.max_sessions = 1;
            self.sessions.truncate(1);
            return;
        }
        let target = self.budget.after_batch(active, self.max_sessions, free);
        if periodic || target == active {
            self.capacity = target;
        }
    }

    pub(super) fn prepare(
        &mut self,
        model: ModelId,
        backend: Backend,
        count: usize,
        cancel: &AtomicBool,
        first: impl FnOnce() -> Result<S>,
        mut extra: impl FnMut(i32) -> Result<S>,
    ) -> Result<()> {
        check(cancel)?;
        if self.backend != Some(backend) {
            // Release the old backend before attempting the fallback.
            self.sessions.clear();
            self.backend = None;
            let primary = first()?;
            check(cancel)?;
            let device = primary.device();
            self.budget = Budget::new(model, device);
            self.capacity = capacity(device, self.cores, self.budget);
            self.max_sessions = if model == ModelId::Gigaam4 && backend == Backend::Cuda {
                parallel_limit(device, self.cores)
            } else {
                self.capacity
            };
            self.sessions.push(primary);
            self.backend = Some(backend);
            self.last_check = Instant::now();
        }
        if backend == Backend::Cuda
            && self.max_sessions > 1
            && self.last_check.elapsed() >= CHECK_INTERVAL
        {
            self.last_check = Instant::now();
            self.check_budget(true);
        } else if backend == Backend::Cuda && self.len() < count.min(self.capacity) {
            self.check_budget(false);
        }
        while self.len() < count.min(self.capacity) {
            check(cancel)?;
            let threads = if self.sessions[0].device().gpu { 1 } else { 4 };
            match extra(threads) {
                Ok(lane) => {
                    self.sessions.push(lane);
                    // This is the next admission check too. Even the final
                    // allocation can consume more than the estimated budget.
                    if backend == Backend::Cuda {
                        self.check_budget(false);
                    }
                }
                Err(SpeechError::Canceled) => return Err(SpeechError::Canceled),
                Err(_) => {
                    // A failed extra allocation is not a failed transcription.
                    // Keep the usable lanes, and don't repeatedly try to allocate.
                    if backend == Backend::Cuda {
                        self.check_budget(false);
                    }
                    self.capacity = self.len();
                    self.max_sessions = self.capacity;
                    break;
                }
            }
        }
        check(cancel)
    }

    // One active call per model. Keep output in submission order even when
    // short passages overtake long ones. Scope waits for all calls on failure.
    pub(super) fn decode(
        &mut self,
        group: &[Cut],
        decode: impl Fn(&mut S, &Cut) -> Result<Vec<Span>> + Sync,
    ) -> Result<Vec<Vec<Span>>> {
        // A later backend can replay an unsuccessful batch. Count each
        // submitted group once, regardless of lanes retired between groups.
        let before = self.active_timings();
        let results = if group.len() == 1 || self.sessions.len() == 1 {
            group
                .iter()
                .map(|cut| decode(&mut self.sessions[0], cut))
                .collect::<Result<_>>()?
        } else {
            let next = AtomicUsize::new(0);
            let mut results = vec![vec![]; group.len()];
            thread::scope(|scope| {
                let mut tasks = Vec::new();
                for session in self.sessions.iter_mut().take(group.len()) {
                    tasks.push(scope.spawn(|| {
                        let mut completed = vec![];
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(cut) = group.get(i) else {
                                break;
                            };
                            completed.push((i, decode(session, cut)?));
                        }
                        Ok::<_, SpeechError>(completed)
                    }));
                }
                for task in tasks {
                    for (i, spans) in task.join().map_err(|_| SpeechError::ProcessLost)?? {
                        results[i] = spans;
                    }
                }
                Ok::<_, SpeechError>(results)
            })?
        };
        let after = self.active_timings();
        self.successful.0 += after.0 - before.0;
        self.successful.1 += after.1 - before.1;
        Ok(results)
    }
}

#[cfg(test)]
mod tests;
