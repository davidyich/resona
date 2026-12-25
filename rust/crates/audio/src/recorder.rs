use crate::{Channel, Chunk, Error, Kind, Result, Timeline, millis, peak, sample};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureState {
    pub kind: Kind,
    pub has_mic: bool,
    pub elapsed: f64,
    pub paused: bool,
    pub mic: f64,
    pub system: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet: Option<u32>,
}

// Fixed 40 ms frames at 16 kHz, independent of the capture helper's packet size.
// This only controls the prompt. Never filter the PCM supplied to storage.
#[derive(Default)]
struct Activity {
    frame: Vec<i16>,
    next_ms: Option<f64>,
    voiced: u16,
    energy: [f32; 16],
}

impl Activity {
    fn observe(&mut self, at: f64, mut pcm: &[i16]) -> Option<f64> {
        // Match Timeline's jitter allowance. Don't join sparse packets into
        // a syllable, or count duplicate packets twice.
        let mut start = self.next_ms.unwrap_or(at);
        if at >= start + 10. {
            self.frame.clear();
            self.voiced = 0;
            self.energy.fill(0.);
            start = at;
        } else if at <= start - 10. {
            let skip = ((start - at) * 16.).round() as usize;
            pcm = pcm.get(skip..)?;
        }
        let mut speech = None;
        while !pcm.is_empty() {
            let n = pcm.len().min(640 - self.frame.len());
            self.frame.extend_from_slice(&pcm[..n]);
            pcm = &pcm[n..];
            start += n as f64 / 16.;
            if self.frame.len() != 640 {
                continue;
            }
            let energy = voiced_energy(&self.frame);
            self.frame.clear();
            self.voiced = (self.voiced << 1) | u16::from(energy > 0.);
            self.energy.rotate_left(1);
            self.energy[15] = energy;
            // Require multiple voiced frames spanning more than one short
            // attack, with a changing envelope. A steady tone is not a turn.
            if energy > 0. && self.voiced.count_ones() >= 5 && self.voiced >> 5 != 0 {
                let mut low = energy;
                let mut high = energy;
                for &e in &self.energy {
                    if e > 0. {
                        low = low.min(e);
                        high = high.max(e);
                    }
                }
                if high > low * 1.6 {
                    speech = Some(start);
                }
            }
        }
        self.next_ms = Some(start);
        speech
    }
}

// Average down to 4 kHz and remove DC. Voiced speech repeats a waveform
// near its fundamental period. Normalize by both subframe energies so a
// quiet voice can qualify and a loud broadband transient alone cannot.
fn voiced_energy(frame: &[i16]) -> f32 {
    let mean = frame.iter().map(|&x| x as i32).sum::<i32>() as f32 / 640.;
    let mut x = [0f32; 160];
    let mut power = 0.;
    for (out, group) in x.iter_mut().zip(frame.chunks_exact(4)) {
        *out = group.iter().map(|&v| v as i32).sum::<i32>() as f32 * 0.25 - mean;
        power += *out * *out;
    }
    if power < 160. * 18. * 18. {
        return 0.;
    }
    // Approximately 70–400 Hz. At most 48 short dot products per frame.
    for lag in 10..=57 {
        let (mut cross, mut a, mut b) = (0., 0., 0.);
        for (&u, &v) in x[lag..].iter().zip(&x) {
            cross += u * v;
            a += u * u;
            b += v * v;
        }
        if cross > 0. && cross * cross > 0.55 * 0.55 * a * b && a.min(b) > power * 0.2 {
            return power;
        }
    }
    0.
}

#[derive(Default)]
struct SilenceReminder {
    last_speech: f64,
    tracks: [Activity; 2],
}

/// Starts at the helper's ready event. All times are milliseconds from that
/// event on one monotonic clock, including after a device switch or pause.
pub struct Recorder {
    state: CaptureState,
    timeline: Timeline,
    paused_at: Option<f64>,
    resumed_at: f64,
    removed: f64,
    observed: [bool; 2],
    reminder: SilenceReminder,
}

#[derive(Debug)]
pub struct Completion {
    /// Persist the tail even on an interruption or missing channel.
    pub chunks: Vec<Chunk>,
    pub duration: f64,
    pub status: Result<()>,
}

impl Recorder {
    pub fn new(kind: Kind, has_mic: bool) -> Self {
        Self {
            state: CaptureState {
                kind,
                has_mic: kind != Kind::Meeting || has_mic,
                elapsed: 0.0,
                paused: false,
                mic: 0.0,
                system: 0.0,
                quiet: None,
            },
            timeline: Timeline::default(),
            paused_at: None,
            resumed_at: 0.0,
            removed: 0.0,
            observed: [false; 2],
            reminder: SilenceReminder::default(),
        }
    }

    pub fn state(&self) -> &CaptureState {
        &self.state
    }

    pub fn elapsed(&self, now: f64) -> f64 {
        (self.paused_at.unwrap_or(now) - self.removed).max(0.0)
    }

    pub fn keep(&mut self) {
        self.state.quiet = None;
        self.reminder = SilenceReminder {
            last_speech: self.state.elapsed,
            ..Default::default()
        };
    }

    /// Call every 100 ms. The displayed peak decays after publishing the tick.
    pub fn tick(&mut self, now: f64, quiet_minutes: u32) -> CaptureState {
        self.state.elapsed = self.elapsed(now);
        if quiet_minutes == 0
            || self
                .state
                .quiet
                .is_some_and(|minutes| minutes != quiet_minutes)
        {
            self.state.quiet = None;
        }
        if self.state.kind == Kind::Meeting
            && !self.state.paused
            && quiet_minutes != 0
            && self.state.quiet.is_none()
            && self.state.elapsed - self.reminder.last_speech >= f64::from(quiet_minutes) * 60_000.0
        {
            self.state.quiet = Some(quiet_minutes);
        }
        let tick = self.state.clone();
        self.state.mic *= 0.55;
        self.state.system *= 0.55;
        tick
    }

    pub fn toggle_pause(&mut self, now: f64) {
        self.state.elapsed = self.elapsed(now);
        self.keep();
        if let Some(start) = self.paused_at.take() {
            self.removed += now - start;
            self.resumed_at = now;
        } else {
            self.paused_at = Some(now);
        }
        self.state.paused = self.paused_at.is_some();
    }

    pub fn switched(&mut self, mic: bool) {
        self.state.has_mic = mic;
        self.state.mic = 0.0;
        self.state.system = 0.0;
        self.keep();
    }

    pub fn push(&mut self, channel: Channel, at: f64, pcm: &[i16]) -> Result<Vec<Chunk>> {
        self.push_with_mic(channel, at, pcm, |_, _| {})
    }

    /// tap sees only the microphone after cutting out user pauses. It may
    /// close or fail independently without losing a successful meeting.
    pub fn push_with_mic(
        &mut self,
        channel: Channel,
        mut at: f64,
        mut pcm: &[i16],
        tap: impl FnOnce(f64, &[i16]),
    ) -> Result<Vec<Chunk>> {
        if self.state.paused {
            return Ok(vec![]);
        }
        if at < self.resumed_at {
            let discard = sample(self.resumed_at - at)?;
            pcm = &pcm[discard.min(pcm.len())..];
            at = self.resumed_at;
        }
        if pcm.is_empty() {
            return Ok(vec![]);
        }
        let elapsed = at - self.removed;
        let chunks = self.timeline.add(channel, elapsed, pcm)?;
        self.observed[channel as usize] = true;
        let amplitude = peak(pcm);
        let meter = match channel {
            Channel::Mic => &mut self.state.mic,
            Channel::System => &mut self.state.system,
        };
        *meter = meter.max((f64::from(amplitude) / 15500.0).min(1.0));
        if self.state.kind == Kind::Meeting
            && self.state.quiet.is_none()
            && (channel == Channel::System || self.state.has_mic)
            && let Some(speech) = self.reminder.tracks[channel as usize].observe(elapsed, pcm)
        {
            self.reminder.last_speech = self.reminder.last_speech.max(speech);
        }
        if channel == Channel::Mic {
            tap(elapsed, pcm);
        }
        Ok(chunks)
    }

    pub fn finish(mut self, stopped: bool) -> Completion {
        let [mic, system] = self.observed;
        let status = if !stopped || !(mic || system) {
            Err(Error::Interrupted)
        } else if self.state.kind == Kind::Meeting && (!system || self.state.has_mic && !mic) {
            Err(Error::MissingTracks)
        } else {
            Ok(())
        };
        Completion {
            chunks: self.timeline.finish(),
            duration: self.timeline.duration(),
            status,
        }
    }
}

/// An independent dictation clipped to key-down/key-up. Devices may deliver
/// packets up to 180 ms late. Poll closed() even when no packets arrive.
pub struct MicrophoneWindow {
    start: f64,
    from: f64,
    until: Option<f64>,
    through: f64,
    closed: bool,
}

impl MicrophoneWindow {
    pub fn new(start: f64) -> Self {
        Self {
            start,
            from: start,
            until: None,
            through: f64::NEG_INFINITY,
            closed: false,
        }
    }

    pub fn resume(&mut self, elapsed: f64) {
        self.from = self.start + elapsed;
    }

    pub fn stop(&mut self, elapsed: f64) {
        if self.until.is_none() {
            self.until = Some(self.start + elapsed);
            self.closed |= self.through >= self.start + elapsed;
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    /// now is the current time on the source's unpaused clock.
    pub fn closed(&mut self, now: f64) -> bool {
        self.closed |= self.until.is_some_and(|end| now >= end + 180.0);
        self.closed
    }

    pub fn push<'a>(&mut self, at: f64, pcm: &'a [i16]) -> Option<(f64, &'a [i16])> {
        if self.closed {
            return None;
        }
        let first = sample((self.from - at).max(0.0)).ok()?;
        let last = match self.until {
            Some(end) => pcm.len().min(sample((end - at).max(0.0)).ok()?),
            None => pcm.len(),
        };
        self.through = self.through.max(at + millis(pcm.len()));
        self.closed |= self.until.is_some_and(|end| self.through >= end);
        (last > first).then(|| {
            (
                (at + millis(first) - self.start).max(0.0),
                &pcm[first..last],
            )
        })
    }
}
