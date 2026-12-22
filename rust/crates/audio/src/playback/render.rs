use super::source::Source;
use crate::{Channel, Result, SAMPLE_RATE};
use std::{collections::VecDeque, f32::consts::PI, sync::LazyLock};

// A 20 ms synthesis hop with a ±10 ms similarity search. Changing the
// analysis hop changes tempo without moving a speaker's pitch.
const HOP: usize = SAMPLE_RATE / 50;
const SEARCH: usize = HOP / 2;
const SCALE: f32 = 1.0 / 32768.0;
static FADE: LazyLock<[f32; HOP]> =
    LazyLock::new(|| std::array::from_fn(|i| (1.0 - (PI * i as f32 / HOP as f32).cos()) * 0.5));

struct Tempo {
    channel: Option<Channel>,
    at: usize,
    step: usize,
    tail: Option<[i16; HOP]>,
}

impl Tempo {
    fn append(&mut self, input: &mut Source, queue: &mut VecDeque<f32>) -> Result<()> {
        if self.step == HOP {
            let mut pcm = [0; HOP];
            input.read(self.channel, self.at, &mut pcm)?;
            queue.extend(pcm.iter().map(|&s| f32::from(s) * SCALE));
        } else {
            let before = if self.tail.is_some() { SEARCH } else { 0 };
            let mut window = [0; HOP * 2 + SEARCH * 2];
            input.read(self.channel, self.at - before, &mut window)?;
            let offset = if let Some(tail) = self.tail.as_ref() {
                let offset = best_overlap(tail, &window);
                for i in 0..HOP {
                    let a = f32::from(tail[i]);
                    let b = f32::from(window[offset + i]);
                    queue.push_back((a + FADE[i] * (b - a)) * SCALE);
                }
                offset
            } else {
                queue.extend(window[..HOP].iter().map(|&s| f32::from(s) * SCALE));
                0
            };
            self.tail = Some(window[offset + HOP..offset + 2 * HOP].try_into().unwrap());
        }
        self.at += self.step;
        Ok(())
    }
}

fn best_overlap(tail: &[i16; HOP], window: &[i16]) -> usize {
    let square = |&s: &i16| f64::from(s).powi(2);
    let energy: f64 = tail.iter().map(square).sum();
    if energy == 0.0 {
        return SEARCH;
    }
    let mut sliding: f64 = window[..HOP].iter().map(square).sum();
    let mut best = f64::NEG_INFINITY;
    let mut offset = SEARCH;
    for start in 0..=2 * SEARCH {
        let signal = &window[start..start + HOP];
        let dot: f64 = tail
            .iter()
            .zip(signal)
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum();
        // Prefer the nearest equivalent peak. Normalizing by the combined
        // energy also penalizes a jump in level at a quiet boundary.
        let score = 2.0 * dot / (energy + sliding) - 0.00001 * start.abs_diff(SEARCH) as f64;
        if score > best {
            best = score;
            offset = start;
        }
        sliding += square(&window[start + HOP]) - square(&window[start]);
    }
    offset
}

// Windowed sinc conversion for native output rates (usually 44.1 or 48 kHz).
// All filtering, decoding and allocation happen away from the device callback.
const TAPS: usize = 24;
const LEFT: usize = TAPS / 2 - 1;
const PHASES: usize = 256;

fn kernel(phase: usize, cutoff: f32) -> [f32; TAPS] {
    let mut weights = std::array::from_fn(|i| {
        let x = PI * (i as f32 - LEFT as f32 - phase as f32 / PHASES as f32);
        let sinc = if x == 0.0 {
            cutoff
        } else {
            (x * cutoff).sin() / x
        };
        sinc * 0.5 * (1.0 + (x / (TAPS / 2) as f32).cos())
    });
    let gain = weights.iter().sum::<f32>();
    weights.iter_mut().for_each(|w| *w /= gain);
    weights
}

pub(super) struct Renderer {
    tempo: Tempo,
    hz: usize,
    phase: usize,
    kernels: Vec<[f32; TAPS]>,
    queue: VecDeque<f32>,
    remaining: u64,
}

impl Renderer {
    pub fn new(start: usize, end: usize, channel: Option<Channel>, rate: f64, hz: usize) -> Self {
        let quarters = (rate * 4.0) as usize;
        let remaining = ((end - start) as u128 * hz as u128 * 4)
            .div_ceil((SAMPLE_RATE * quarters) as u128) as u64;
        let mut queue = VecDeque::with_capacity(HOP + TAPS);
        queue.resize(LEFT, 0.0);
        let kernels = if hz == SAMPLE_RATE {
            Vec::new()
        } else {
            let cutoff = (hz as f32 / SAMPLE_RATE as f32).min(1.0);
            (0..=PHASES).map(|p| kernel(p, cutoff)).collect()
        };
        Self {
            tempo: Tempo {
                channel,
                at: start,
                step: HOP * quarters / 4,
                tail: None,
            },
            hz,
            phase: 0,
            queue,
            kernels,
            remaining,
        }
    }

    pub fn finished(&self) -> bool {
        self.remaining == 0
    }

    pub fn render(&mut self, input: &mut Source, out: &mut Vec<f32>) -> Result<()> {
        out.clear();
        let frames = self.remaining.min((self.hz / 50) as u64) as usize;
        for _ in 0..frames {
            if self.queue.len() < TAPS {
                self.tempo.append(input, &mut self.queue)?;
            }
            let sample = if self.kernels.is_empty() {
                self.queue[LEFT]
            } else {
                let index = (self.phase * PHASES + self.hz / 2) / self.hz;
                self.kernels[index]
                    .iter()
                    .zip(&self.queue)
                    .map(|(w, s)| w * s)
                    .sum::<f32>()
                    .clamp(-1.0, 1.0)
            };
            out.push(sample);
            self.phase += SAMPLE_RATE;
            self.queue.drain(..self.phase / self.hz);
            self.phase %= self.hz;
        }
        self.remaining -= frames as u64;
        Ok(())
    }
}
