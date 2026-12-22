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

#[derive(Default)]
struct SilenceReminder {
    last_sound: f64,
    window: Option<f64>,
    loud: usize,
}

impl SilenceReminder {
    fn observe(&mut self, elapsed: f64, pcm: &[i16], amplitude: u16) {
        if amplitude < 340 {
            return;
        }
        if self.window.is_none_or(|start| elapsed - start >= 1000.0) {
            self.window = Some(elapsed);
            self.loud = 0;
        }
        let energy: i64 = pcm.iter().step_by(8).map(|&x| i64::from(x).pow(2)).sum();
        if energy > (145 * 145) * pcm.len().div_ceil(8) as i64 {
            self.loud += pcm.len();
        }
        if self.loud >= 1600 {
            self.last_sound = elapsed;
        }
    }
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
            last_sound: self.state.elapsed,
            ..Default::default()
        };
    }

    /// Call every 100 ms. The displayed peak decays after publishing the tick.
    pub fn tick(&mut self, now: f64, quiet_minutes: u32) -> CaptureState {
        self.state.elapsed = self.elapsed(now);
        if self.state.kind == Kind::Meeting
            && !self.state.paused
            && quiet_minutes != 0
            && self.state.quiet.is_none()
            && self.state.elapsed - self.reminder.last_sound >= f64::from(quiet_minutes) * 60_000.0
        {
            self.state.quiet = Some(quiet_minutes);
        }
        let tick = self.state.clone();
        self.state.mic *= 0.55;
        self.state.system *= 0.55;
        tick
    }

    pub fn toggle_pause(&mut self, now: f64) {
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
        if self.state.kind == Kind::Meeting && self.state.quiet.is_none() {
            self.reminder.observe(self.state.elapsed, pcm, amplitude);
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
