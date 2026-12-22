use super::super::{Channel, RATE, Region, Segment, cuts};
use super::*;

fn device(free: u64) -> Device {
    Device {
        kind: "cuda".into(),
        name: "fixture".into(),
        gpu: true,
        dedicated: true,
        free: free << 20,
        total: 16376 << 20,
    }
}

#[test]
fn project_the_worker_limit_from_free_memory_and_keep_headroom() {
    for (mib, workers) in [
        (0, 1),
        (1934, 1),
        (2494, 1),
        (6143, 1),
        (6144, 2),
        (10240, 4),
        (14336, 6),
        (16376, 6),
    ] {
        assert_eq!(capacity(&device(mib), 28, Budget::STANDARD), workers);
    }
    assert_eq!(capacity(&device(16376), 4, Budget::STANDARD), 2);
    for (mib, workers) in [
        (0, 1),
        (1024, 1),
        (1536, 2),
        (1800, 3),
        (2200, 4),
        (4096, 6),
        (16376, 6),
    ] {
        let d = device(mib);
        let budget = Budget::new(ModelId::Gigaam4, &d);
        assert_eq!(capacity(&d, 28, budget), workers);
        assert!((512 << 20..=2 << 30).contains(&budget.reserve));
        if workers > 1 {
            assert!(d.free - workers as u64 * budget.per_model >= budget.reserve);
        }
        assert_eq!(Budget::new(ModelId::Whisper, &d).per_model, SESSION_BUDGET);
    }
    let budget = Budget::new(ModelId::Gigaam4, &device(1700));
    assert_eq!(budget.after_batch(3, 6, Some(1155 << 20)), 4);
    assert_eq!(budget.after_batch(4, 6, Some(700 << 20)), 4);
    assert_eq!(budget.after_batch(4, 6, Some(510 << 20)), 1);
    assert_eq!(budget.after_batch(4, 6, None), 1);
    assert_eq!(budget.after_batch(4, 4, Some(1800 << 20)), 4);
}

// An isolated replacement for the native decoder and the driver's free
// memory counter. All scheduling, retries and timestamp projection are real.
struct Synthetic<'a> {
    device: Device,
    free: &'a AtomicUsize,
    completed: usize,
}

impl<'a> Synthetic<'a> {
    fn new(free: &'a AtomicUsize) -> Self {
        Self {
            device: device(free.load(Ordering::Relaxed) as u64),
            free,
            completed: 0,
        }
    }

    fn decode(&mut self, cut: &Cut) -> Result<Vec<Span>> {
        self.completed += 1;
        let label = cut.owned.start / RATE;
        Ok(vec![
            Span {
                start: 50,
                end: 450,
                text: format!("first {label}"),
            },
            Span {
                start: 550,
                end: 950,
                text: format!("second {label}"),
            },
        ])
    }
}

impl Lane for Synthetic<'_> {
    fn device(&self) -> &Device {
        &self.device
    }
    fn current_free(&self) -> Option<u64> {
        let n = self.free.load(Ordering::Relaxed);
        (n != usize::MAX).then_some((n as u64) << 20)
    }
    fn timings(&self) -> (f64, f64) {
        (2. * self.completed as f64, self.completed as f64)
    }
}

fn batch(start: usize) -> Vec<Cut> {
    let regions = (start..start + 2 * BATCH)
        .step_by(2)
        .flat_map(|second| {
            let first = second * RATE;
            [0, 1].map(|speaker| Region {
                first: first + speaker * RATE / 2,
                end: first + (speaker + 1) * RATE / 2,
                speaker: Some(speaker as i32),
                continues: false,
            })
        })
        .collect();
    let first = start * RATE;
    let samples = vec![0.1; 2 * BATCH * RATE];
    let group = cuts(
        &samples,
        first,
        first..first + samples.len(),
        regions,
        false,
        true,
    );
    assert_eq!(group.len(), BATCH);
    group
}

fn verify_batch(start: usize, group: &[Cut], result: Vec<Vec<Span>>) {
    let mut previous = None;
    let mut transcript = vec![];
    assert_eq!(result.len(), group.len());
    for (cut, spans) in group.iter().zip(result) {
        cut.append(
            spans,
            Channel::System,
            start * RATE,
            &mut previous,
            &mut transcript,
        );
    }
    let expected = (start..start + 2 * BATCH)
        .step_by(2)
        .flat_map(|second| {
            [("first", 50), ("second", 550)].map(|(word, offset)| Segment {
                start: (second * 1000 + offset) as f64,
                end: (second * 1000 + offset + 400) as f64,
                text: format!("{word} {second}"),
                channel: Channel::System,
                turn_start: true,
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(transcript, expected);
}

fn run_batch<'a>(
    pool: &mut Pool<Synthetic<'a>>,
    free: &'a AtomicUsize,
    index: usize,
    expected: usize,
) {
    let start = 3 + 2 * BATCH * index;
    let group = batch(start);
    pool.prepare(
        ModelId::Gigaam4,
        Backend::Cuda,
        BATCH,
        &AtomicBool::new(false),
        || Ok(Synthetic::new(free)),
        |threads| {
            assert_eq!(threads, 1);
            Ok(Synthetic::new(free))
        },
    )
    .unwrap();
    assert_eq!(pool.len(), expected);
    verify_batch(
        start,
        &group,
        pool.decode(&group, Synthetic::decode).unwrap(),
    );
    let calls = ((index + 1) * BATCH) as f64;
    assert_eq!(pool.timings(), (2. * calls, calls));
}

#[test]
fn pressure_retires_decoders_without_losing_turns_or_timing_and_next_job_recovers() {
    for missing in [511, usize::MAX] {
        let free = AtomicUsize::new(1800);
        let mut pool = Pool::new(28);
        run_batch(&mut pool, &free, 0, 3);
        for (i, (mib, active)) in [(1155, 4), (700, 4), (missing, 1), (4096, 1)]
            .into_iter()
            .enumerate()
        {
            free.store(mib, Ordering::Relaxed);
            pool.last_check -= CHECK_INTERVAL;
            run_batch(&mut pool, &free, i + 1, active);
        }
        drop(pool);
        run_batch(&mut Pool::new(28), &free, 0, 6);
    }
}

#[test]
fn vram_drop_during_startup_releases_extra_lanes_before_the_first_decode() {
    for (count, mib) in [(BATCH, 500), (BATCH, usize::MAX), (2, 500), (2, usize::MAX)] {
        let free = AtomicUsize::new(4096);
        let mut pool = Pool::new(28);
        let mut loads = 0;
        pool.prepare(
            ModelId::Gigaam4,
            Backend::Cuda,
            count,
            &AtomicBool::new(false),
            || Ok(Synthetic::new(&free)),
            |_| {
                loads += 1;
                let lane = Synthetic::new(&free);
                free.store(mib, Ordering::Relaxed);
                Ok(lane)
            },
        )
        .unwrap();
        assert_eq!(loads, 1);
        assert_eq!(pool.len(), 1);
        run_batch(&mut pool, &free, 0, 1);
    }
}

#[test]
fn failed_extra_decoder_keeps_the_healthy_pool_and_never_retries_that_allocation() {
    for (free_after_failure, active) in [(4096, 2), (500, 1)] {
        let free = AtomicUsize::new(4096);
        let mut pool = Pool::new(28);
        let mut loads = 0;
        let mut backend = Backend::Cuda;
        let group = batch(3);
        let result = backend
            .retry(|lane| {
                pool.prepare(
                    ModelId::Gigaam4,
                    lane,
                    BATCH,
                    &AtomicBool::new(false),
                    || Ok(Synthetic::new(&free)),
                    |_| {
                        loads += 1;
                        if loads == 1 {
                            return Ok(Synthetic::new(&free));
                        }
                        free.store(free_after_failure, Ordering::Relaxed);
                        Err(SpeechError::Native(3))
                    },
                )?;
                pool.decode(&group, Synthetic::decode)
            })
            .unwrap();
        assert_eq!(backend, Backend::Cuda);
        assert_eq!(loads, 2);
        assert_eq!(pool.len(), active);
        verify_batch(3, &group, result);
        free.store(4096, Ordering::Relaxed);
        pool.last_check -= CHECK_INTERVAL;
        run_batch(&mut pool, &free, 1, active);
    }
}

#[test]
fn cancellation_during_a_load_never_starts_another_decoder_or_backend() {
    let free = AtomicUsize::new(4096);
    let cancel = AtomicBool::new(false);
    let mut pool = Pool::new(28);
    let mut backend = Backend::Cuda;
    let mut loads = 0;
    let result = backend.retry(|lane| {
        pool.prepare(
            ModelId::Gigaam4,
            lane,
            BATCH,
            &cancel,
            || Ok(Synthetic::new(&free)),
            |_| {
                loads += 1;
                cancel.store(true, Ordering::Relaxed);
                Ok(Synthetic::new(&free))
            },
        )
    });
    assert!(matches!(result, Err(SpeechError::Canceled)));
    assert_eq!(loads, 1);
    assert_eq!(backend, Backend::Cuda);
    assert_eq!(pool.timings(), (0., 0.));
}

#[test]
fn failed_decode_replays_the_whole_group_before_publishing_segments() {
    let free = AtomicUsize::new(1800);
    let mut pool = Pool::new(28);
    run_batch(&mut pool, &free, 0, 3);
    let start = 3 + 2 * BATCH;
    let group = batch(start);
    let mut backend = Backend::Cuda;
    let mut attempts = vec![];
    let result = backend
        .retry(|lane| {
            attempts.push(lane);
            pool.prepare(
                ModelId::Gigaam4,
                lane,
                BATCH,
                &AtomicBool::new(false),
                || {
                    let mut session = Synthetic::new(&free);
                    session.device.kind = "vulkan".into();
                    Ok(session)
                },
                |_| panic!("one Vulkan lane is enough"),
            )?;
            pool.decode(&group, |decoder, cut| {
                if lane == Backend::Cuda && cut.owned.start == (start + 4) * RATE {
                    Err(SpeechError::Native(4))
                } else {
                    decoder.decode(cut)
                }
            })
        })
        .unwrap();
    assert_eq!(attempts, [Backend::Cuda, Backend::Vulkan]);
    verify_batch(start, &group, result);
    assert_eq!(pool.len(), 1);
    let completed = 2. * BATCH as f64;
    assert_eq!(pool.timings(), (2. * completed, completed));
}
