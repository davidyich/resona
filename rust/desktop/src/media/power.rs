//! Aggregate UI ownership, independent of which window is visible.
//! A paused recorder still owns the lease. A stopped one owns it until the
//! final FLAC and metadata have been committed, or the failure handled.
use crate::Resona;
use gpui::Context;
use resona_audio::SleepBlocker;

#[derive(Default)]
pub(super) struct Power {
    working: bool,
    guard: Option<SleepBlocker>,
    #[cfg(test)]
    counts: std::rc::Rc<std::cell::Cell<(usize, usize)>>,
}

impl Power {
    fn set(&mut self, working: bool) {
        if self.working == working {
            return;
        }
        self.working = working;
        self.guard = working.then(|| self.acquire()).flatten();
    }

    #[cfg(not(test))]
    fn acquire(&self) -> Option<SleepBlocker> {
        // A missing power-management service must not prevent recording.
        // Retry on the next job, not on every level tick.
        SleepBlocker::acquire().ok()
    }

    #[cfg(test)]
    fn acquire(&self) -> Option<SleepBlocker> {
        let counts = self.counts.clone();
        let (held, released) = counts.get();
        counts.set((held + 1, released));
        Some(SleepBlocker::simulated(move || {
            let (held, released) = counts.get();
            counts.set((held, released + 1));
        }))
    }
}

impl Resona {
    pub(crate) fn observe_audio_power(cx: &mut Context<Self>) {
        cx.observe_self(|app, _| {
            let working = app.media.active.is_some()
                || app.is_dictating()
                || app.asr.is_some()
                || app.media.speech.busy()
                || app.imports_busy();
            app.media.power.set(working);
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::Power;
    #[test]
    fn dropping_the_app_releases_a_live_guard_exactly_once() {
        let mut power = Power::default();
        let counts = power.counts.clone();
        power.set(true);
        power.set(true);
        assert_eq!(counts.get(), (1, 0));
        drop(power);
        assert_eq!(counts.get(), (1, 1));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "hidden GPUI host, fake power assertions, capture and ASR"]
    fn hidden_overlapping_operations_release_on_error_and_cancel() -> anyhow::Result<()> {
        use crate::{compact::render_test::hidden_steps, media::Update};
        use anyhow::ensure;
        use gpui::div;
        let mut step = 0;
        let mut id = String::new();
        hidden_steps(
            |_, _| div(),
            move |root, _, cx| {
                let counts = root.read(cx).media.power.counts.clone();
                match step {
                    0 => {
                        ensure!(counts.get() == (0, 0));
                        id = root.update(cx, |app, cx| app.synthetic_recording(cx))?;
                    }
                    1 => {
                        ensure!(counts.get() == (1, 0));
                        root.update(cx, |app, cx| {
                            app.asr = Some(("other-job".into(), Default::default()));
                            cx.notify();
                        });
                    }
                    2 => {
                        ensure!(counts.get() == (1, 0));
                        root.update(cx, |app, cx| {
                            assert!(app.receive(
                                &id,
                                false,
                                Update::Done(Err(resona_audio::Error::Interrupted)),
                                cx
                            ));
                            assert!(app.error.is_some());
                        });
                    }
                    3 => {
                        ensure!(counts.get() == (1, 0));
                        root.update(cx, |app, cx| {
                            app.cancel_asr();
                            app.asr = None;
                            cx.notify();
                        });
                    }
                    4 => {
                        ensure!(counts.get() == (1, 1));
                        id = root.update(cx, |app, cx| app.synthetic_recording(cx))?;
                    }
                    5 => {
                        ensure!(counts.get() == (2, 1));
                        root.update(cx, |app, cx| {
                            assert!(app.receive(
                                &id,
                                false,
                                Update::Done(Err(resona_audio::Error::Canceled)),
                                cx
                            ));
                        });
                    }
                    6 => {
                        ensure!(counts.get() == (2, 2));
                        return Ok(true);
                    }
                    _ => unreachable!(),
                }
                step += 1;
                Ok(false)
            },
        )
    }
}
