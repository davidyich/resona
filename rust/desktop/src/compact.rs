//! Compact recorder state is owned by the main Resona entity. Moving between
//! windows keeps the same draft, waveform, attachments and operation targets.
mod attachments;
mod draft;
#[cfg(all(test, windows))]
mod interaction;
mod materials;
mod progress;
mod recording;
pub(crate) use recording::SidebarRecorder;
#[cfg(all(test, windows))]
pub(crate) mod render_test;
#[cfg(all(test, any(windows, all(target_os = "macos", feature = "gpu-probe"))))]
mod scroll_test;
pub(crate) mod waveform;
use crate::{Resona, editor::Editor, style::icon};
use gpui::{prelude::*, *};
use resona_audio::{CaptureState, Kind};
use resona_platform::Island;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

const METER_SAMPLES: usize = 52;

#[derive(Default)]
pub(crate) struct State {
    session: Option<Session>,
}

/// Keep only the final meter samples through the fold, without retaining an
/// editable draft or leaving its controls active after recording has ended.
#[derive(Clone, Copy)]
pub(crate) struct LastMeter {
    meeting: bool,
    system: [f32; METER_SAMPLES],
    mic: Option<[f32; METER_SAMPLES]>,
}

impl LastMeter {
    fn view(self, lang: crate::Language, p: crate::Palette) -> Div {
        let caption = if self.meeting {
            lang.t("Встреча", "Meeting")
        } else {
            lang.t("Заметка", "Note")
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(20.))
            .gap(px(3.))
            .child(
                div()
                    .text_center()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(caption),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(METER_SAMPLES as f32 * 4.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .when(self.meeting, |el| {
                        el.child(waveform::recording("last-system", self.system, p.accent))
                    })
                    .when_some(self.mic, |el, mic| {
                        el.child(waveform::recording("last-mic", mic, p.muted))
                    }),
            )
    }
}

impl State {
    pub(crate) fn last_meter(&self) -> Option<LastMeter> {
        let session = self.session.as_ref()?;
        Some(LastMeter {
            meeting: session.kind == Kind::Meeting,
            system: session.system,
            mic: session.has_mic_meter().then_some(session.mic),
        })
    }
}

struct Session {
    id: String,
    kind: Kind,
    sample: Option<CaptureState>,
    awaiting_continue: bool,
    system: [f32; METER_SAMPLES],
    mic: [f32; METER_SAMPLES],
    title: Entity<Editor>,
    notes: Entity<Editor>,
    pub scroll: draft::DraftScroll,
    dirty: draft::Changes,
    references: draft::ReferenceKey,
    scheduled: bool,
    confirm: bool,
    discard: bool,
    attaching: bool,
    all_files: bool,
    files_focus: FocusHandle,
    attach_focus: FocusHandle,
    more_focus: FocusHandle,
    close_focus: FocusHandle,
    keep_focus: FocusHandle,
    error: Option<String>,
    previews: BTreeMap<String, (Option<Arc<Image>>, i16)>,
    last_removed_angle: Option<i16>,
    done: Option<resona_audio::Result<bool>>,
}

impl Session {
    fn has_mic_meter(&self) -> bool {
        self.kind == Kind::Note || self.sample.as_ref().is_none_or(|s| s.has_mic)
    }
}

impl State {
    pub(crate) fn is_recording(&self) -> bool {
        self.session.is_some()
    }

    pub fn tick(&mut self, id: &str, state: &CaptureState) {
        if let Some(s) = self.session.as_mut().filter(|s| s.id == id) {
            if !state.paused {
                append(&mut s.mic, state.mic);
                append(&mut s.system, state.system);
            }
            let mut sample = state.clone();
            // The worker can have queued more ticks before it saw Continue.
            // Suppress those until the reset has reached the UI.
            if s.awaiting_continue {
                s.awaiting_continue = sample.quiet.is_some();
                sample.quiet = None;
            }
            s.sample = Some(sample);
        }
    }
}

fn append(history: &mut [f32], level: f64) {
    let signal = if level.is_finite() && level > 0.003 {
        (level.sqrt() * 1.65).min(1.) as f32
    } else {
        0.
    };
    history.rotate_left(1);
    *history.last_mut().unwrap() = signal;
}

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub size: Size<Pixels>,
    pub panel: Island,
    pub(crate) menu: Option<Island>,
    pub(crate) progress: Option<Island>,
}

fn island(x: f64, y: f64, w: f64, h: f64, r: f64) -> Island {
    Island {
        left: x,
        top: y,
        width: w,
        height: h,
        radius: r,
        opacity: 1.,
    }
}

impl Layout {
    fn recording_size(&mut self, dimensions: Size<Pixels>) {
        self.size = dimensions;
        self.panel.width = f64::from(f32::from(dimensions.width)) - 18.;
        self.panel.height = f64::from(f32::from(dimensions.height)) - 18.;
        if let Some(menu) = &mut self.menu {
            menu.top = self.panel.top + self.panel.height - 260.;
        }
    }

    pub fn regions(&self, recording: bool) -> Vec<Island> {
        let mut regions = vec![self.panel];
        if !recording {
            regions.extend(self.menu);
        }
        regions.extend(self.progress);
        regions
    }

    /// Keep a full-size host until the closing frame. Only the visible
    /// rounded panel is included in the OS region, never the unused space.
    pub fn position_moving_panel(
        &mut self,
        below: bool,
        changing_height: bool,
        recording_host: Size<Pixels>,
    ) {
        let height = if changing_height {
            f32::from(recording_host.height).max(322.)
        } else {
            76.
        };
        let width = f32::from(recording_host.width).max(362.);
        self.size = size(px(width), px(height));
        self.panel.left = (f64::from(width) - self.panel.width) * 0.5;
        self.panel.top = if below {
            9.
        } else {
            f64::from(height) - 9. - self.panel.height
        };
        // A new transcription can start before the recorder has folded.
        // Its accessory must never overlap the closing editor.
        self.menu = None;
        self.progress = None;
    }

    fn new(single: bool, recording: bool, menu: Option<Kind>, progress: bool, below: bool) -> Self {
        if recording {
            return Self {
                size: size(px(362.), px(322.)),
                panel: island(9., 9., 344., 304., 22.),
                menu: menu.map(|kind| {
                    let width = if kind == Kind::Meeting { 272. } else { 248. };
                    // Above the footer and aligned with its leading edge.
                    island(19., 53., width, 203., 16.)
                }),
                progress: None,
            };
        }
        let dock = if single { 204. } else { 344. };
        let width = if menu.is_some() { 362. } else { dock + 18. };
        let height = if menu.is_some() { 368. } else { 76. } + if progress { 30. } else { 0. };
        let bar_y = if below { 9. } else { height - 67. };
        let panel = island((width - dock) / 2., bar_y, dock, 58., 29.);
        let menu = menu.map(|kind| {
            let w = if kind == Kind::Meeting { 272. } else { 248. };
            island(
                width - 9. - w,
                if below { 72. } else { height - 359. },
                w,
                287.,
                16.,
            )
        });
        let progress = progress.then(|| {
            island(
                (width - 82.) / 2.,
                if below { height - 33. } else { 7. },
                82.,
                26.,
                13.,
            )
        });
        Self {
            size: size(px(width as f32), px(height as f32)),
            panel,
            menu,
            progress,
        }
    }
}

fn surface(rect: Island) -> Div {
    div()
        .absolute()
        .left(px(rect.left as f32))
        .top(px(rect.top as f32))
        .w(px(rect.width as f32))
        .h(px(rect.height as f32))
        .rounded(px(rect.radius as f32))
        .overflow_hidden()
}

// Keep native move areas behind the controls and out of drop targets.
fn drag_surface() -> Div {
    crate::style::move_area(div().absolute().inset_0().cursor_grab())
}

impl Resona {
    #[cfg(any(
        all(test, windows),
        all(
            debug_assertions,
            target_os = "macos",
            not(test),
            feature = "gpu-probe",
            feature = "test-channel",
            not(feature = "installed")
        )
    ))]
    pub(crate) fn fixture_progress(&mut self, running: bool, cx: &mut Context<Self>) {
        const ID: &str = "synthetic-compact-progress";
        if running {
            let job = Arc::new(crate::speech::Job::default());
            job.progress(0.63);
            self.asr = Some((ID.to_owned(), job));
        } else {
            self.asr.take_if(|(id, _)| id == ID);
        }
        cx.notify();
    }

    #[cfg(any(
        all(test, windows),
        all(
            debug_assertions,
            target_os = "macos",
            not(test),
            feature = "gpu-probe",
            feature = "test-channel",
            not(feature = "installed")
        )
    ))]
    pub(crate) fn fixture_recording(&mut self, recording: bool, cx: &mut Context<Self>) {
        const ID: &str = "synthetic-window-session";
        if recording {
            self.start_recording_draft(ID, Kind::Meeting, cx);
            for step in 0..METER_SAMPLES as u32 {
                self.compact.tick(
                    ID,
                    &CaptureState {
                        kind: Kind::Meeting,
                        elapsed: 61_000. + 100. * f64::from(step),
                        has_mic: true,
                        paused: false,
                        mic: f64::from(step % 8) * 0.035,
                        system: f64::from((step + 3) % 12) * 0.025,
                        quiet: None,
                    },
                );
            }
        } else {
            self.compact.session.take_if(|s| s.id == ID);
        }
        cx.notify();
    }

    pub(crate) fn focus_quiet_action(&self, win: &mut Window, cx: &mut App) {
        if let Some(session) = self.compact.session.as_ref()
            && !session.confirm
            && session.error.is_none()
        {
            session.keep_focus.focus(win, cx);
        }
    }

    pub(crate) fn dismiss_quiet(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.compact.session.as_mut()
            && let Some(sample) = session.sample.as_mut()
            && sample.quiet.take().is_some()
        {
            session.awaiting_continue = true;
            self.quiet_changed(cx);
            cx.notify();
        }
    }

    pub(crate) fn quiet_prompt(&self) -> Option<(&str, u32)> {
        let session = self.compact.session.as_ref()?;
        Some((&session.id, session.sample.as_ref()?.quiet?))
    }

    pub(crate) fn compact_layout(&self) -> Layout {
        self.compact_layout_for(self.source_menu_kind(), None)
    }

    pub(crate) fn compact_layout_for(
        &self,
        menu: Option<Kind>,
        pending_progress: Option<f64>,
    ) -> Layout {
        let prefs = self.profile.library.settings();
        let single = (prefs["meetingsEnabled"] == false || prefs["voiceNotesEnabled"] == false)
            && self.recording_state().is_none();
        let transcription = self
            .first_transcription(self.processing_dictation_id())
            .is_some();
        let progress = self.recording_state().is_none() && (transcription || self.analysis_busy());
        let mut layout = Layout::new(
            single,
            self.compact.session.is_some(),
            menu,
            progress || pending_progress.is_some(),
            self.windows.below,
        );
        if self.compact.is_recording() {
            layout.recording_size(self.windows.recording_size);
        }
        if (transcription || pending_progress.is_some())
            && let Some(pill) = &mut layout.progress
        {
            pill.width = pending_progress.unwrap_or(73.);
            pill.left = (f64::from(f32::from(layout.size.width)) - pill.width) / 2.;
        }
        layout
    }

    pub(crate) fn compact_geometry(&self) -> (Size<Pixels>, Vec<Island>) {
        let layout = self.compact_layout();
        (layout.size, layout.regions(self.compact.is_recording()))
    }

    fn compact_controls(&self, idle: bool, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let pinned = self.profile.library.settings()["pinned"] != false;
        let name = if pinned {
            l.t("Открепить окно", "Unpin window")
        } else {
            l.t("Поверх других окон", "Keep on top")
        };
        let pin = if pinned {
            include_bytes!("../art/Pin.svg").as_slice()
        } else {
            include_bytes!("../art/PinOff.svg").as_slice()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(1.))
            .when(idle, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .pl(px(2.))
                        .h(px(34.))
                        .cursor_grab()
                        .child(
                            icon(include_bytes!("../art/GripVertical.svg"), 16.)
                                .text_color(p.muted),
                        ),
                )
            })
            .child(
                p.button("mini-expand", l.t("Развернуть приложение", "Expand app"))
                    .size(px(34.))
                    .rounded_full()
                    .occlude()
                    .child(icon(include_bytes!("../art/Maximize2.svg"), 16.).text_color(p.muted))
                    .on_click(cx.listener(|app, _, win, cx| app.show_library(win, cx))),
            )
            .child(
                p.button("mini-pin", name)
                    .size(px(34.))
                    .rounded_full()
                    .occlude()
                    .aria_toggled(pinned.into())
                    .child(icon(pin, 15.).text_color(if pinned { p.ink } else { p.muted }))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.save_setting(json!({"pinned":!pinned}), cx)
                    })),
            )
    }

    fn compact_idle(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let choice = self.source_kind();
        let name = if choice == Kind::Meeting {
            l.t("Записать встречу", "Record meeting")
        } else {
            l.t("Записать заметку", "Record note")
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .gap(px(6.))
            .child(self.compact_controls(true, cx))
            .when_some(self.recorder_modes(true, cx), |el, modes| {
                #[cfg(all(test, windows))]
                let modes = modes.on_children_prepainted(render_test::measure_modes);
                el.child(modes.occlude())
            })
            .child(
                self.audio_source_button(cx)
                    .rounded_full()
                    .occlude()
                    .when(self.source_menu_kind().is_none(), |el| el.bg(p.secondary)),
            )
            .child(
                p.control("mini-record", name)
                    .tooltip(crate::appearance::hint(
                        self.recording_hint(
                            l.t("Начать запись", "Start recording"),
                            choice,
                            "start",
                        ),
                        p,
                    ))
                    .size(px(34.))
                    .rounded_full()
                    .occlude()
                    .bg(rgb(0xf04450))
                    .hover(|el| el.bg(rgb(0xde2736)))
                    .child(div().size(px(12.)).rounded_full().bg(white()))
                    .on_click(cx.listener(|app, _, _, cx| app.record(cx))),
            )
    }

    #[cfg(all(test, windows))]
    pub(crate) fn compact(&self, cx: &Context<Self>) -> Div {
        self.compact_frame(self.compact_layout(), None, cx)
    }

    pub(crate) fn compact_frame(
        &self,
        layout: Layout,
        tail: Option<&LastMeter>,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let dark = p.bg.l < 0.5;
        let fill = if dark { rgb(0x181818) } else { rgb(0xffffff) };
        let alpha = match (self.windows.glass, cfg!(windows), dark) {
            (false, _, _) => 1.,
            (true, true, true) => 0.78,
            (true, true, false) => 0.8,
            // On a white desktop the dark panel must still leave room for
            // the lighter transport strip and the red stop control.
            (true, false, true) => 0.88,
            (true, false, false) => 0.34,
        };
        let folding = self.compact.session.is_none() && layout.panel.height > 58.;
        let content = if let Some(last) = tail.filter(|_| folding) {
            // Idle controls must never sit at one end of a taller backing.
            // Collapse the outgoing meter first. Only the 58 px pill may
            // contain the ready-to-record controls.
            last.view(self.lang, p)
        } else if let Some(s) = &self.compact.session {
            // Keep the live controls at the visible bottom edge for both
            // native anchors. Clip the draft above them while it opens.
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(self.windows.recording_size.height - px(18.))
                .child(self.recording_workspace(s, true, cx))
        } else if self.is_dictating() {
            self.compact_dictation(cx)
        } else {
            div().size_full().child(crate::motion::reveal_option(
                "idle-commands",
                self.compact_idle(cx),
            ))
        };
        // The drag surface sits behind the controls. Clickable elements and
        // labels shield their hitboxes; gaps and margins remain draggable.
        let drag = drag_surface().when(self.compact.session.is_some(), |el| el.h(px(44.)));
        div()
            .size_full()
            .font_family(crate::style::FONT)
            .relative()
            .child(
                surface(layout.panel)
                    .bg(fill.opacity(alpha))
                    .shadow(vec![p.floating_edge()])
                    .child(drag)
                    .child(content),
            )
            .children(layout.menu.and_then(|m| self.source_panel(Some(m), cx)))
            .children(layout.progress.and_then(|r| self.compact_progress(r, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Layout};
    use gpui::{px, size};

    #[test]
    fn resized_recording_keeps_clear_margins_and_footer_menu_alignment_through_the_fold() {
        let host = size(px(620.), px(510.));
        for below in [false, true] {
            let mut recording = Layout::new(false, true, Some(Kind::Meeting), false, below);
            recording.recording_size(host);
            assert_eq!(recording.panel.left, 9.);
            assert_eq!(recording.panel.top, 9.);
            assert_eq!(recording.panel.width, 602.);
            assert_eq!(recording.panel.height, 492.);
            let menu = recording.menu.unwrap();
            assert_eq!(
                recording.panel.top + recording.panel.height - 52. - menu.top - menu.height,
                5.
            );
            for height in [492., 380., 180., 58.] {
                recording.panel.height = height;
                recording.position_moving_panel(below, true, host);
                assert_eq!(recording.size, host);
                assert_eq!(recording.panel.left * 2. + recording.panel.width, 620.);
                assert_eq!(
                    if below {
                        recording.panel.top
                    } else {
                        510. - recording.panel.top - height
                    },
                    9.
                );
                assert!(recording.menu.is_none() && recording.progress.is_none());
            }
            let idle = Layout::new(false, false, None, false, below);
            assert_eq!(idle.size, size(px(362.), px(76.)));
        }
    }

    #[test]
    fn mini_expansion_keeps_the_bar_centered_with_transparent_gaps() {
        for single in [true, false] {
            for below in [true, false] {
                let base = Layout::new(single, false, None, false, below);
                assert_eq!(
                    base.size,
                    size(px(if single { 222. } else { 362. }), px(76.))
                );
                for menu in [Some(Kind::Meeting), Some(Kind::Note), None] {
                    let expanded = Layout::new(single, false, menu, true, below);
                    let panel = expanded.panel;
                    if let Some(menu) = expanded.menu {
                        assert_eq!(expanded.size.height, px(398.));
                        let pill = expanded.progress.unwrap();
                        assert_eq!(
                            if below {
                                pill.top - menu.top - menu.height
                            } else {
                                menu.top - pill.top - pill.height
                            },
                            6.
                        );
                    }
                    let popup = expanded.menu.or(expanded.progress).unwrap();
                    assert_eq!(panel.width, base.panel.width);
                    assert_eq!(
                        panel.left * 2. + panel.width,
                        f64::from(f32::from(expanded.size.width))
                    );
                    assert_eq!(
                        if below {
                            popup.top - panel.top - panel.height
                        } else {
                            panel.top - popup.top - popup.height
                        },
                        if menu.is_some() { 5. } else { 6. }
                    );
                    assert_eq!(
                        if below {
                            panel.top
                        } else {
                            f64::from(f32::from(expanded.size.height)) - panel.top - panel.height
                        },
                        9.
                    );
                }
                let recording = Layout::new(single, true, Some(Kind::Meeting), true, below);
                assert_eq!(recording.size, size(px(362.), px(322.)));
                assert!(recording.progress.is_none());
                let menu = recording.menu.unwrap();
                let footer_top = recording.panel.top + recording.panel.height - 10. - 42.;
                assert_eq!(footer_top - menu.top - menu.height, 5.);
                assert_eq!(menu.left, recording.panel.left + 10.);
            }
        }
    }
}
