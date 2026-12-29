use super::Dictation;
use crate::{
    Resona,
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use resona_audio::CaptureState;
use resona_dictation::DeliveryId;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndicatorPhase {
    Starting,
    Recording,
    Paused,
    Processing,
    Inserting,
    Sent,
    NotInserted,
    Unconfirmed,
    Done,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverlayCommand {
    Pause,
    Stop,
}

/// Only levels and status are exposed to the surface. The recording id stays
/// with its owner so a late callback cannot update a newer dictation.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Indicator {
    pub session: u64,
    pub phase: IndicatorPhase,
    pub language: Language,
    pub hands_free: bool,
    pub glass: bool,
    pub elapsed: f64,
    pub mic: f64,
    pub percent: u8,
    pub no_speech: bool,
    pub levels: [u8; 17],
}

pub(super) struct Display {
    id: String,
    phase: IndicatorPhase,
    elapsed: f64,
    mic: f64,
    pub hands_free: bool,
    no_speech: bool,
    levels: [u8; 17],
    delivery: Option<DeliveryId>,
    stop_failed: bool,
    dismiss: Option<Instant>,
}

impl Display {
    fn complete(&mut self, phase: IndicatorPhase) {
        use IndicatorPhase::*;
        self.delivery = None;
        self.phase = phase;
        let ms = if matches!(phase, Done | Sent) {
            950
        } else {
            2900
        };
        self.dismiss = Some(Instant::now() + Duration::from_millis(ms));
    }
}

impl Dictation {
    pub(crate) fn start(&mut self, id: &str, hands_free: bool) {
        self.serial = self.serial.wrapping_add(1);
        self.indicator = Some(Display {
            id: id.into(),
            phase: IndicatorPhase::Starting,
            elapsed: 0.,
            mic: 0.,
            hands_free,
            no_speech: false,
            levels: [1; 17],
            delivery: None,
            stop_failed: false,
            dismiss: None,
        });
    }

    pub(crate) fn tick(&mut self, id: &str, state: &CaptureState) {
        if let Some(display) = self.indicator.as_mut().filter(|s| {
            s.id == id
                && matches!(
                    s.phase,
                    IndicatorPhase::Starting | IndicatorPhase::Paused | IndicatorPhase::Recording
                )
        }) {
            display.phase = if state.paused {
                IndicatorPhase::Paused
            } else {
                IndicatorPhase::Recording
            };
            display.elapsed = state.elapsed;
            display.mic = if state.mic.is_finite() {
                state.mic.clamp(0., 1.)
            } else {
                0.
            };
            if !state.paused {
                let peak = if display.mic <= 0.003 {
                    0.
                } else {
                    (display.mic.sqrt() * 1.65).min(1.)
                };
                display.levels.rotate_left(1);
                display.levels[16] = 1 + (9. * peak).round() as u8;
            }
        }
    }

    pub(crate) fn processing(&mut self, id: &str) {
        if let Some(display) = self.indicator.as_mut().filter(|s| s.id == id) {
            display.phase = IndicatorPhase::Processing;
        }
    }

    pub(crate) fn finish(&mut self, id: &str, success: bool, no_speech: bool) {
        if let Some(display) = self.indicator.as_mut().filter(|s| s.id == id) {
            display.no_speech = no_speech;
            display.complete(if !success {
                IndicatorPhase::Failed
            } else {
                IndicatorPhase::Done
            });
        }
    }

    // An overlay command can fail before the recording is saved. Remember that
    // failure across the processing phase without claiming the text exists yet.
    pub(super) fn stop_failed(&mut self) {
        if let Some(display) = &mut self.indicator {
            display.stop_failed = true;
        }
    }

    pub(super) fn rejected_stop(&self, id: &str) -> bool {
        self.indicator
            .as_ref()
            .is_some_and(|s| s.id == id && s.stop_failed)
    }

    pub(super) fn insertion_started(&mut self, id: &str, delivery: DeliveryId, timeout: Duration) {
        if let Some(display) = self.indicator.as_mut().filter(|s| s.id == id) {
            display.phase = IndicatorPhase::Inserting;
            display.delivery = Some(delivery);
            display.dismiss = Some(Instant::now() + timeout);
        }
    }

    pub(super) fn insertion_failed(&mut self, id: &str) {
        if let Some(display) = self.indicator.as_mut().filter(|s| s.id == id) {
            display.complete(IndicatorPhase::NotInserted);
        }
    }

    // A closed helper invalidates the one outstanding delivery in this display.
    pub(super) fn delivery_finished(&mut self, delivery: Option<DeliveryId>, sent: bool) -> bool {
        let Some(display) = self.indicator.as_mut().filter(|s| {
            s.phase == IndicatorPhase::Inserting && delivery.is_none_or(|id| s.delivery == Some(id))
        }) else {
            return false;
        };
        display.complete(if sent {
            IndicatorPhase::Sent
        } else {
            IndicatorPhase::NotInserted
        });
        true
    }

    pub(super) fn expire_indicator(&mut self, now: Instant) -> bool {
        let Some(display) = self
            .indicator
            .as_mut()
            .filter(|s| s.dismiss.is_some_and(|t| now >= t))
        else {
            return false;
        };
        if display.phase == IndicatorPhase::Inserting {
            display.complete(IndicatorPhase::Unconfirmed);
        } else {
            self.indicator = None;
        }
        true
    }
}

impl Resona {
    pub(crate) fn live_dictation_id(&self) -> Option<&str> {
        self.dictation.indicator.as_ref().map(|s| s.id.as_str())
    }

    pub(crate) fn processing_dictation_id(&self) -> Option<&str> {
        self.dictation
            .indicator
            .as_ref()
            .filter(|s| s.phase == IndicatorPhase::Processing)
            .map(|s| s.id.as_str())
    }

    pub(crate) fn dictation_indicator(&self) -> Option<super::Indicator> {
        let s = self.dictation.indicator.as_ref()?;
        Some(Indicator {
            session: self.dictation.serial,
            phase: s.phase,
            language: self.lang,
            hands_free: s.hands_free,
            glass: self.profile.library.settings()["glass"] == true
                && !resona_platform::preferences::current().reduce_transparency,
            elapsed: s.elapsed,
            mic: s.mic,
            percent: self
                .transcription_percent(self.live_dictation_id()?)
                .unwrap_or_default(),
            no_speech: s.no_speech,
            levels: s.levels,
        })
    }

    pub(crate) fn control_dictation(
        &mut self,
        session: u64,
        cmd: super::OverlayCommand,
        cx: &mut Context<Self>,
    ) {
        use super::IndicatorPhase::*;
        if let Some(s) = self
            .dictation_indicator()
            .filter(|s| s.session == session && matches!(s.phase, Starting | Recording | Paused))
        {
            match cmd {
                OverlayCommand::Pause if s.phase != Starting => self.pause_dictation(),
                OverlayCommand::Stop => {
                    if let Some(target) = self.media.dictation_target()
                        && self.dictation.keys.overlay_stop(target).is_err()
                    {
                        self.revoke_target();
                        self.dictation.stop_failed();
                    }
                    self.stop_dictation();
                }
                _ => return,
            }
            cx.notify();
        }
    }

    pub(crate) fn dictation_overlay(
        &self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let s = self.dictation_indicator()?;
        let session = s.session;
        let motion = win.use_keyed_state(("fallback-width", session as usize), cx, |_, _| {
            crate::motion::SurfaceMotion::default()
        });
        let (panel, t) = motion.update(cx, |motion, _| s.frame(motion));
        if t < 1. {
            win.request_animation_frame();
        }
        Some(
            div()
                .absolute()
                .bottom(px(20.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(s.capsule(
                    panel,
                    t,
                    false,
                    cx.listener(move |app, _, _, cx| {
                        app.control_dictation(session, OverlayCommand::Pause, cx)
                    }),
                    cx.listener(move |app, _, _, cx| {
                        app.control_dictation(session, OverlayCommand::Stop, cx)
                    }),
                )),
        )
    }
}

// Filled shapes from ui/indicator.html, distinct from the outline player icons.
const PLAY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M3 3Q3 1 5 2L13 7Q15 8 13 9L5 14Q3 15 3 13Z"/></svg>"#;
const PAUSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M3 3Q3 2 4 2H5.5Q6.5 2 6.5 3V13Q6.5 14 5.5 14H4Q3 14 3 13ZM9.5 3Q9.5 2 10.5 2H12Q13 2 13 3V13Q13 14 12 14H10.5Q9.5 14 9.5 13Z"/></svg>"#;

impl Indicator {
    pub(crate) fn width(self) -> f64 {
        match self.phase {
            IndicatorPhase::Done | IndicatorPhase::Unconfirmed => 138.,
            IndicatorPhase::Processing
            | IndicatorPhase::Failed
            | IndicatorPhase::Inserting
            | IndicatorPhase::Sent
            | IndicatorPhase::NotInserted => 184.,
            _ => 232.,
        }
    }

    pub(crate) fn frame(
        self,
        motion: &mut crate::motion::SurfaceMotion,
    ) -> (resona_platform::Island, f32) {
        let mut panel = resona_platform::Island {
            left: 0.,
            top: 12.,
            width: self.width(),
            height: 48.,
            radius: 24.,
            opacity: 1.,
        };
        let progress = motion.frame(&mut panel, crate::motion::Transition::Dictation);
        panel.left = (252. - panel.width) * 0.5;
        (panel, progress)
    }

    // Keep controls and geometry identical if a native window cannot be opened.
    pub(crate) fn capsule(
        self,
        panel: resona_platform::Island,
        progress: f32,
        detached: bool,
        pause: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        stop: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        use IndicatorPhase::*;
        let s = self;
        let p = crate::style::Palette::new(true);
        let l = s.language;
        let label = match s.phase {
            Starting => l.t("Включаем микрофон", "Starting microphone"),
            Paused => l.t("Пауза", "Paused"),
            Recording if s.hands_free => l.t("Диктовка без удержания", "Hands-free dictation"),
            Recording => l.t("Идёт диктовка", "Dictating"),
            Done | Unconfirmed => l.t("Сохранено", "Saved"),
            Inserting => l.t("Вставка…", "Inserting…"),
            Sent => l.t("Текст передан", "Text sent"),
            NotInserted => l.t("Не вставлено", "Not inserted"),
            Processing => l.t("Расшифровка", "Transcribing"),
            Failed if s.no_speech => l.t("Речь не услышана", "No speech detected"),
            Failed => l.t("Проверьте диктовки", "Check dictations"),
        };
        let mut row = div()
            .flex()
            .gap(px(6.))
            .items_center()
            .justify_center()
            .text_color(white())
            .text_size(px(13.))
            .line_height(px(20.))
            .whitespace_nowrap()
            .font_features(crate::style::tabular_numbers())
            .font_weight(FontWeight::MEDIUM)
            .relative()
            .top(px(4. * (1. - progress)))
            .opacity(0.35 + 0.65 * progress)
            .w(px((s.width() - 4.) as f32))
            .flex_none()
            .h(px(44.));
        row = if matches!(s.phase, Recording | Paused | Starting) {
            let paused = s.phase == Paused;
            let name = if paused {
                l.t("Продолжить", "Resume")
            } else {
                l.t("Пауза", "Pause")
            };
            let session = s.session;
            let seconds = (s.elapsed / 1000.) as u64;
            let glyph = if paused { PLAY } else { PAUSE };
            row.pl(px(14.))
                .pr(px(6.))
                .child(
                    div()
                        .size(px(7.))
                        .flex_none()
                        .rounded_full()
                        .when(s.phase == Recording, |el| {
                            el.shadow(vec![
                                BoxShadow::new(px(0.), px(0.), rgba(0xff5b6d59).into())
                                    .blur_radius(px(7.)),
                            ])
                        })
                        .bg(rgb(if s.phase == Recording {
                            0xff636e
                        } else {
                            0xe5bc7b
                        })),
                )
                .child(
                    div()
                        .flex_none()
                        .child(format!("{:02}:{:02}", seconds / 60, seconds % 60)),
                )
                .child(crate::compact::waveform::dictation(
                    ("indicator-wave", session as usize),
                    s.levels,
                    white(),
                    paused,
                ))
                .child(
                    p.control("dictation-pause", name)
                        .size(px(32.))
                        .flex_none()
                        .rounded_full()
                        .bg(white().opacity(0.10))
                        .hover(|s| s.bg(white().opacity(0.22)))
                        .child(icon(glyph, 16.).text_color(white()))
                        .when(s.phase == Starting, |b| {
                            b.opacity(0.5).cursor_default().tab_index(-1)
                        })
                        .when(s.phase != Starting, |b| b.on_click(pause)),
                )
                .child(
                    p.control(
                        "dictation-stop",
                        l.t("Завершить диктовку", "Finish dictation"),
                    )
                    .size(px(32.))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(0xf45761))
                    .hover(|s| s.bg(rgb(0xff6a74)))
                    .child(div().size(px(12.)).rounded(px(3.)).bg(white()))
                    .on_click(stop),
                )
        } else {
            row.when(matches!(s.phase, Done | Sent), |el| {
                el.child(icon(include_bytes!("../../art/Check.svg"), 15.).text_color(white()))
            })
            .when(s.phase == NotInserted, |el| el.text_color(rgb(0xff9ca4)))
            .when(matches!(s.phase, Processing | Inserting), |el| {
                el.child(crate::style::spinner(white()))
            })
            .child(match (s.phase, s.percent) {
                (Processing, 0) => format!("{label}…"),
                (Processing, pct) => format!("{label} · {pct}%"),
                _ => label.to_owned(),
            })
        };
        div()
            .id("dictation-status")
            .when(!detached, |el| {
                crate::motion::popup(el, "dictation-fallback", 0.5, 1., 0.05)
            })
            .role(Role::Status)
            .aria_label(label)
            .when(s.phase == Processing && s.percent > 0, |el| {
                el.aria_value(format!("{}%", s.percent))
            })
            .occlude()
            .w(px(panel.width as f32))
            .h(px(panel.height as f32))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(panel.radius as f32))
            .overflow_hidden()
            .bg(linear_gradient(
                165.,
                linear_color_stop(rgb(0x2c2c32), 0.),
                linear_color_stop(rgb(0x19191c), 1.),
            ))
            // Composite the two glass fills once so only the inset hairline draws the rim.
            .when(s.glass, |el| el.bg(rgba(0x28282dbd)))
            .shadow(if detached {
                vec![p.floating_edge()]
            } else {
                p.floating_shadow()
            })
            .child(row)
    }
}

#[cfg(test)]
mod tests {
    use super::{Dictation, IndicatorPhase};

    #[test]
    fn rejected_stop_survives_processing_only_for_its_recording() {
        let mut dict = Dictation::default();
        dict.start("a", true);
        dict.stop_failed();
        dict.processing("a");
        assert!(dict.rejected_stop("a"));
        dict.insertion_failed("a");
        assert_eq!(
            dict.indicator.as_ref().unwrap().phase,
            IndicatorPhase::NotInserted
        );
        dict.start("b", false);
        assert!(!dict.rejected_stop("b"));
        dict.insertion_failed("a");
        assert_eq!(
            dict.indicator.as_ref().unwrap().phase,
            IndicatorPhase::Starting
        );
        dict.finish("b", true, false);
        assert_eq!(dict.indicator.as_ref().unwrap().phase, IndicatorPhase::Done);
    }

    #[test]
    fn delivery_timeout_is_neutral_and_helper_loss_is_a_failure() {
        use super::{Duration, Instant};
        let mut dict = Dictation::default();
        let deadline = Instant::now() + Duration::from_secs(10);
        dict.start("a", true);
        let display = dict.indicator.as_mut().unwrap();
        display.phase = IndicatorPhase::Inserting;
        display.dismiss = Some(deadline);
        assert!(!dict.expire_indicator(Instant::now()));
        assert!(dict.expire_indicator(deadline));
        assert_eq!(
            dict.indicator.as_ref().unwrap().phase,
            IndicatorPhase::Unconfirmed
        );
        assert!(!dict.delivery_finished(None, false));
        let dismiss = dict.indicator.as_ref().unwrap().dismiss.unwrap();
        assert!(dict.expire_indicator(dismiss));
        assert!(dict.indicator.is_none());
        dict.start("b", false);
        dict.indicator.as_mut().unwrap().phase = IndicatorPhase::Inserting;
        assert!(dict.delivery_finished(None, false));
        assert_eq!(
            dict.indicator.as_ref().unwrap().phase,
            IndicatorPhase::NotInserted
        );
    }

    #[test]
    fn stale_progress_and_completion_cannot_replace_the_new_capture() {
        let mut dict = Dictation::default();
        dict.start("a", false);
        dict.processing("a");
        dict.start("b", true);
        dict.finish("a", true, false);
        let mut rec = resona_audio::Recorder::new(resona_audio::Kind::Dictation, true);
        rec.push(resona_audio::Channel::Mic, 0., &[15500; 320])
            .unwrap();
        dict.tick("b", &rec.tick(100., 0));
        let s = dict.indicator.as_ref().unwrap();
        assert_eq!(s.phase, IndicatorPhase::Recording);
        assert!(s.dismiss.is_none());
        assert_eq!(s.levels[16], 10);
        assert_eq!(dict.serial, 2);
        dict.processing("b");
        dict.tick("b", &rec.tick(200., 0));
        assert_eq!(
            dict.indicator.as_ref().unwrap().phase,
            IndicatorPhase::Processing
        );
        dict.finish("b", false, true);
        let s = dict.indicator.unwrap();
        assert!(s.no_speech && s.dismiss.is_some());
    }
}
