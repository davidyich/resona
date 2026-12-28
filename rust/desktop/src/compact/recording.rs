use super::{LastMeter, Session, draft::DraftViewport, waveform};
use crate::{Resona, style::icon};
use gpui::{prelude::*, *};
use resona_audio::Kind;
use std::time::Instant;

pub(super) const RECORDING_CONTROL: Pixels = px(34.);
pub(super) const SECTION_GAP: Pixels = px(4.);
const FOOTER_INSET: Pixels = px(4.);
// The heading is centered between equally wide insets.
const HEADING_INSET: Pixels = px(80.);

struct SidebarHeight {
    recording: bool,
    from: Pixels,
    to: Pixels,
    start: Instant,
}

impl SidebarHeight {
    fn new(recording: bool, height: Pixels, now: Instant) -> Self {
        Self {
            recording,
            from: height,
            to: height,
            start: now,
        }
    }

    fn frame(&mut self, recording: bool, height: Pixels, now: Instant, reduce: bool) -> Pixels {
        let moving = self.from != self.to
            && now.duration_since(self.start) < crate::motion::RECORDER_TRANSITION;
        if reduce || (!moving && recording == self.recording) {
            *self = Self::new(recording, height, now);
            return height;
        }
        let current = if moving {
            let t = crate::motion::recorder_easing(now.duration_since(self.start));
            self.from + (self.to - self.from) * t
        } else {
            self.to
        };
        if recording != self.recording || height != self.to {
            *self = Self {
                recording,
                from: current,
                to: height,
                start: now,
            };
        }
        current
    }
}

#[derive(IntoElement)]
pub(crate) struct SidebarRecorder {
    pub(crate) body: Div,
    pub(crate) target: Pixels,
    pub(crate) idle: Pixels,
    pub(crate) meter: Option<LastMeter>,
    pub(crate) lang: crate::Language,
    pub(crate) palette: crate::Palette,
}

impl RenderOnce for SidebarRecorder {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let state = win.use_keyed_state("sidebar-recorder-height", cx, |_, _| {
            let initial = if self.meter.is_some() {
                self.idle
            } else {
                self.target
            };
            (SidebarHeight::new(false, initial, now), None)
        });
        let (height, tail) = state.update(cx, |(height, tail), _| {
            let current = height.frame(
                self.meter.is_some(),
                self.target,
                now,
                resona_platform::preferences::current().reduce_motion,
            );
            if self.meter.is_some() || current == self.target {
                *tail = self.meter;
            }
            (current, *tail)
        });
        if height != self.target {
            win.request_animation_frame();
        }
        let body = if let Some(tail) = tail.filter(|_| self.meter.is_none()) {
            tail.view(self.lang, self.palette)
        } else {
            // Reveal the draft from the bottom. Its footer, caret layout and
            // attachment strip already occupy their final positions.
            self.body
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(self.target)
        };
        div()
            .relative()
            .w_full()
            .h(height)
            .when(height != self.target, |frame| frame.overflow_hidden())
            .child(body)
    }
}

fn elapsed(ms: f64) -> String {
    let seconds = (ms / 1000.) as u64;
    let mmss = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
    if seconds >= 3600 {
        format!("{}:{mmss}", seconds / 3600)
    } else {
        mmss
    }
}

impl Resona {
    pub(crate) fn recording_sidebar_height(&self) -> Pixels {
        (self.profile.size.height - px(360.)).clamp(px(248.), px(382.))
    }

    pub(crate) fn recording_sidebar(&self, cx: &Context<Self>) -> Option<Div> {
        let s = self.compact.session.as_ref()?;
        Some(
            self.recording_workspace(s, false, cx)
                .h(self.recording_sidebar_height()),
        )
    }

    fn recording_heading(&self, s: &Session, floating: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let caption = match &s.sample {
            None => l.t("Подключение", "Connecting"),
            Some(sample) if sample.paused => l.t("На паузе", "Paused"),
            _ if s.kind == Kind::Meeting => l.t("Встреча", "Meeting"),
            _ => l.t("Заметка", "Note"),
        };
        let glyph = if s.kind == Kind::Meeting {
            include_bytes!("../../art/Video.svg").as_slice()
        } else {
            include_bytes!("../../art/Mic.svg").as_slice()
        };
        let close = if s.all_files {
            l.t("Свернуть вложения", "Collapse attachments")
        } else {
            l.t("Отменить запись", "Discard recording")
        };
        let label = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(6.))
            .when(floating, |el| el.occlude())
            .child(icon(glyph, 16.).flex_none())
            .child(div().truncate().child(caption));
        #[cfg(all(test, windows))]
        let label = label.on_children_prepainted(super::interaction::measure_heading);
        let caption = div()
            .flex()
            .min_w_0()
            .h_full()
            .items_center()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.muted)
            .when(floating, |el| {
                el.absolute()
                    .top_0()
                    .left(HEADING_INSET)
                    .right(HEADING_INSET)
                    .justify_center()
            })
            .when(!floating, |el| el.flex_1())
            .child(label);
        let heading = div()
            .relative()
            .flex()
            .flex_none()
            .h(RECORDING_CONTROL)
            .items_center()
            .mb(px(2.))
            .gap(px(4.))
            .when(floating, |el| {
                el.child(self.compact_controls(false, cx).mr_auto())
            })
            .child(caption)
            .when(!s.confirm, |el| {
                el.child(
                    p.control("recording-close", close)
                        .tooltip(crate::appearance::hint(close, p))
                        .map(|button| {
                            if s.all_files {
                                button.text_color(p.muted).hover(|style| style.bg(p.active))
                            } else {
                                p.danger_secondary(button, true)
                                    .bg(transparent_black())
                                    .text_color(p.muted)
                            }
                        })
                        .track_focus(&s.close_focus)
                        .size(RECORDING_CONTROL)
                        .flex_none()
                        .rounded(px(8.))
                        .when(floating, |el| el.occlude().mr(FOOTER_INSET))
                        .child(icon(include_bytes!("../../art/X.svg"), 15.))
                        .on_click(cx.listener(|app, _, win, cx| {
                            if let Some(s) = &mut app.compact.session {
                                if s.all_files {
                                    s.all_files = false;
                                    s.more_focus.focus(win, cx);
                                } else {
                                    s.confirm = true;
                                    s.error = None;
                                    s.keep_focus.focus(win, cx);
                                }
                                cx.notify();
                            }
                        })),
                )
            });
        #[cfg(all(test, windows))]
        let heading = heading.on_children_prepainted(super::interaction::measure_heading_row);
        heading
    }

    fn recording_discard(&self, s: &Session, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let title = l.t("Удалить запись?", "Discard recording?");
        let keep = l.t("Оставить", "Keep");
        let discard = l.t("Удалить", "Discard");
        let id = s.id.clone();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .rounded(px(12.))
            .p(px(10.))
            .bg(p.active)
            .shadow(vec![p.floating_edge()])
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_size(px(13.)).line_height(px(17.)).child(l.t(
                "Запись и вложения будут удалены без расшифровки и анализа.",
                "The recording and attachments will be deleted without transcription or analysis.",
            )))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        p.secondary_button("recording-keep", keep)
                            .track_focus(&s.keep_focus)
                            .h(RECORDING_CONTROL)
                            .rounded(px(8.))
                            .flex_1()
                            .child(keep)
                            .on_click(cx.listener(|app, _, win, cx| {
                                if let Some(s) = &mut app.compact.session {
                                    s.confirm = false;
                                    s.close_focus.focus(win, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        p.action_fill(p.control("confirm-discard", discard), !s.attaching, true)
                            .h(RECORDING_CONTROL)
                            .rounded(px(8.))
                            .flex_1()
                            .child(discard)
                            .when(!s.attaching, |el| {
                                el.on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(s) = app
                                        .compact
                                        .session
                                        .as_mut()
                                        .filter(|s| s.id == id && s.confirm && !s.attaching)
                                    {
                                        s.discard = true;
                                        app.tray_stop();
                                        cx.notify();
                                    }
                                }))
                            }),
                    ),
            );
        div().flex_none().child(crate::scrollbar::vertical(
            "recording-discard-scroll",
            div().max_h(px(168.)),
            div()
                .id("recording-discard")
                .map(|d| crate::motion::popup(d, "recording-discard-motion", 0.5, 1., 0.05))
                .role(Role::AlertDialog)
                .aria_label(title)
                .child(body),
            p.ink,
        ))
    }

    fn recording_footer(&self, s: &Session, floating: bool, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let paused = s.sample.as_ref().is_some_and(|sample| sample.paused);
        let has_mic = s.has_mic_meter();
        let time = elapsed(s.sample.as_ref().map_or(0., |sample| sample.elapsed));
        let pause = if paused {
            l.t("Продолжить", "Resume")
        } else {
            l.t("Пауза", "Pause")
        };
        let glyph = if paused {
            include_bytes!("../../art/Play.svg").as_slice()
        } else {
            include_bytes!("../../art/Pause.svg").as_slice()
        };
        let row = div()
            .flex()
            .items_center()
            .flex_none()
            .gap(px(if floating { 4. } else { 2. }))
            .h(RECORDING_CONTROL + FOOTER_INSET * 2.)
            .p(FOOTER_INSET)
            .pl(px(8.))
            .rounded(px(12.))
            .bg(p.active)
            .child(
                div()
                    .min_w_0()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(crate::style::tabular_numbers())
                    .truncate()
                    .child(time),
            )
            .child(div().size(RECORDING_CONTROL).flex_none().when(
                !s.all_files && s.sample.is_some(),
                |el| {
                    el.child(
                        self.audio_source_button(cx)
                            .rounded(px(8.))
                            .when(floating, |el| el.occlude()),
                    )
                },
            ))
            .child(
                div().relative().h(px(23.)).flex_1().min_w(px(14.)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(3.))
                        .when(s.kind == Kind::Meeting, |el| {
                            el.child(waveform::recording(
                                ("system-wave", s.title.entity_id()),
                                s.system,
                                p.accent,
                            ))
                        })
                        .when(has_mic, |el| {
                            el.child(waveform::recording(
                                ("mic-wave", s.title.entity_id()),
                                s.mic,
                                p.muted,
                            ))
                        }),
                ),
            )
            .child(
                p.button("recording-pause", pause)
                    .when(floating, |el| el.occlude())
                    .tooltip(crate::appearance::hint(pause, p))
                    .when(s.sample.is_none(), |b| {
                        b.opacity(0.5).cursor_default().tab_stop(false)
                    })
                    .size(RECORDING_CONTROL)
                    .flex_none()
                    .rounded(px(8.))
                    .child(icon(glyph, 16.).text_color(p.ink))
                    .when(s.sample.is_some(), |b| {
                        b.on_click(cx.listener(|app, _, _, cx| {
                            app.tray_pause();
                            cx.notify();
                        }))
                    }),
            )
            .child(
                p.action_fill(
                    p.control(
                        "recording-stop",
                        l.t("Остановить и сохранить", "Stop and save"),
                    ),
                    !s.attaching,
                    true,
                )
                .when(floating, |el| el.occlude())
                .tooltip(crate::appearance::hint(
                    self.recording_hint(
                        l.t("Остановить и сохранить", "Stop and save"),
                        s.kind,
                        "stop",
                    ),
                    p,
                ))
                .size(RECORDING_CONTROL)
                .flex_none()
                .rounded(px(8.))
                .child(div().size(px(13.)).rounded(px(2.)).bg(if s.attaching {
                    p.muted
                } else {
                    white()
                }))
                .when(!s.attaching, |b| {
                    b.on_click(cx.listener(|app, _, _, cx| {
                        app.tray_stop();
                        cx.notify();
                    }))
                }),
            );
        #[cfg(all(test, windows))]
        let row = row.on_children_prepainted(super::interaction::measure_footer);
        if floating {
            div()
                .relative()
                .flex_none()
                .child(super::drag_surface())
                .child(row)
        } else {
            row
        }
    }

    pub(super) fn recording_workspace(
        &self,
        s: &Session,
        floating: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let body = if s.confirm {
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .px(px(if floating { 8. } else { 0. }))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(s.title.read(cx).value().to_owned()),
                )
                .when(floating && !s.notes.read(cx).value().is_empty(), |el| {
                    el.child(s.notes.read(cx).recording_disabled(p))
                })
        } else if s.all_files {
            self.attachments(floating, cx)
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(DraftViewport {
                    owner: cx.weak_entity(),
                    title: s.title.clone(),
                    notes: s.notes.clone(),
                    scroll: s.scroll.clone(),
                    floating,
                    palette: p,
                })
                .child(self.attachments(floating, cx))
        };
        let mut group = div()
            .size_full()
            .font_family(crate::style::FONT)
            .flex()
            .flex_col()
            .gap(SECTION_GAP)
            .p(if floating {
                px(10.)
            } else {
                crate::workspace::RECORDER_INSET
            })
            .child(self.recording_heading(s, floating, cx))
            .child(body)
            .when(!s.confirm, |el| {
                el.drag_over::<ExternalPaths>(move |style, _, _, _| {
                    style.bg(p.accent.opacity(0.10))
                })
            })
            .on_drop(cx.listener(|app, text: &String, _, cx| {
                cx.stop_propagation();
                app.append_recording_notes(text, cx);
            }))
            .capture_action(cx.listener(|app, _: &crate::editor::Paste, win, cx| {
                if app
                    .compact
                    .session
                    .as_ref()
                    .is_some_and(|s| s.notes.read(cx).reference_open())
                {
                    // The picker owns a separate search field.
                    return;
                }
                cx.stop_propagation();
                if !cfg!(test)
                    && let Some(item) = cx.read_from_clipboard()
                {
                    app.paste_recording(item, win, cx);
                }
            }))
            .on_drop(cx.listener(|app, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                app.attach_recording_files(paths.paths(), cx);
            }))
            .capture_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                let Some(s) = &mut app.compact.session else {
                    return;
                };
                if event.keystroke.key == "enter" && s.title.focus_handle(cx).is_focused(win) {
                    s.notes.focus_handle(cx).focus(win, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape" && (s.confirm || s.all_files) {
                    if s.confirm {
                        s.close_focus.focus(win, cx);
                    } else {
                        s.more_focus.focus(win, cx);
                    }
                    s.confirm = false;
                    s.all_files = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        if let Some(error) = &s.error {
            group = group.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(rgb(0xf04450))
                    .child(div().flex_1().truncate().child(error.clone()))
                    .child(
                        p.button("dismiss-recording-error", l.t("Закрыть", "Close"))
                            .size(px(24.))
                            .child(icon(include_bytes!("../../art/X.svg"), 14.))
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(s) = &mut app.compact.session {
                                    s.error = None;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        } else if !s.confirm
            && let Some(minutes) = s.sample.as_ref().and_then(|sample| sample.quiet)
        {
            let label = l.t("Продолжать", "Continue");
            let id = s.id.clone();
            let message = format!(
                "{} {minutes} {}",
                l.t("Нет речи", "No speech for"),
                l.t("мин", "min")
            );
            group = group.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.))
                    .child(div().flex_1().min_w_0().child(message))
                    .child(
                        p.button("recording-continue", label)
                            .track_focus(&s.keep_focus)
                            .h(RECORDING_CONTROL)
                            .text_color(p.accent)
                            .child(label)
                            .on_click(cx.listener(move |app, _, win, cx| {
                                if let Some(session) = &app.compact.session
                                    && session.id == id
                                    && session.keep_focus.is_focused(win)
                                {
                                    session.notes.focus_handle(cx).focus(win, cx);
                                }
                                app.keep_recording(&id, cx);
                            })),
                    ),
            );
        }
        group.child(if s.confirm {
            self.recording_discard(s, cx)
        } else {
            self.recording_footer(s, floating, cx)
        })
    }

    pub(super) fn compact_dictation(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let state = self.dictation_indicator();
        let paused = self.dictation_paused();
        let starting = state.is_none_or(|s| s.phase == crate::dictation::IndicatorPhase::Starting);
        let label = if starting {
            l.t("Подключение", "Connecting")
        } else if paused {
            l.t("На паузе", "Paused")
        } else if state.is_some_and(|s| s.hands_free) {
            l.t("Без рук", "Hands-free")
        } else {
            l.t("Диктовка", "Dictation")
        };
        let glyph = if paused {
            include_bytes!("../../art/Play.svg").as_slice()
        } else {
            include_bytes!("../../art/Pause.svg").as_slice()
        };
        let levels = state.map_or([1; 17], |s| s.levels);
        div()
            .size_full()
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .occlude()
                    .child(label)
                    .child(
                        div()
                            .text_color(p.muted)
                            .child(elapsed(state.map_or(0., |s| s.elapsed))),
                    ),
            )
            .child(waveform::dictation(
                "mini-dictation-wave",
                levels,
                p.accent,
                paused,
            ))
            .child(
                p.button(
                    "mini-dictation-pause",
                    if paused {
                        l.t("Продолжить", "Resume")
                    } else {
                        l.t("Пауза", "Pause")
                    },
                )
                .size(px(34.))
                .rounded_full()
                .occlude()
                .child(icon(glyph, 16.).text_color(p.ink))
                .when(starting, |d| d.opacity(0.5).tab_index(-1))
                .when(!starting, |d| {
                    d.on_click(cx.listener(|app, _, _, cx| {
                        app.pause_dictation();
                        cx.notify();
                    }))
                }),
            )
            .child(
                p.control(
                    "mini-dictation-stop",
                    l.t("Остановить и сохранить", "Stop and save"),
                )
                .size(px(34.))
                .rounded_full()
                .occlude()
                .bg(rgb(0xf04450))
                .child(div().size(px(13.)).rounded(px(2.)).bg(white()))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.stop_dictation();
                    cx.notify();
                })),
            )
            .child(self.compact_controls(false, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::SidebarHeight;
    use crate::motion::RECORDER_TRANSITION;
    use gpui::px;
    use std::time::{Duration, Instant};

    #[test]
    fn sidebar_recorder_height_keeps_its_position_when_reversed() {
        let now = Instant::now();
        let mut height = SidebarHeight::new(false, px(74.), now);
        assert_eq!(height.frame(true, px(248.), now, false), px(74.));
        let mid = now + Duration::from_millis(64);
        let expanded = height.frame(true, px(248.), mid, false);
        assert!(expanded > px(74.) && expanded < px(248.));
        assert_eq!(height.frame(false, px(74.), mid, false), expanded);
        let shrinking = height.frame(false, px(74.), mid + Duration::from_millis(40), false);
        assert!(shrinking < expanded && shrinking > px(74.));
        assert_eq!(
            height.frame(false, px(74.), mid + RECORDER_TRANSITION, false),
            px(74.)
        );
        assert_eq!(
            height.frame(true, px(248.), mid + RECORDER_TRANSITION, true),
            px(248.)
        );
    }

    #[test]
    fn sidebar_recorder_retargets_when_the_window_resizes_mid_transition() {
        let start = Instant::now();
        let mut height = SidebarHeight::new(false, px(34.), start);
        assert_eq!(height.frame(true, px(248.), start, false), px(34.));
        let middle = start + Duration::from_millis(32);
        let expanding = height.frame(true, px(248.), middle, false);
        assert!(expanding > px(34.) && expanding < px(248.));
        assert_eq!(height.frame(true, px(382.), middle, false), expanding);
        let later = middle + Duration::from_millis(36);
        let expanded = height.frame(true, px(382.), later, false);
        assert!(expanded > expanding && expanded < px(382.));
        assert_eq!(height.frame(false, px(34.), later, false), expanded);
        assert_eq!(height.frame(false, px(34.), later, true), px(34.));
    }
}
