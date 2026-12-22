use crate::{Resona, dictation::IndicatorPhase, player::time, style::icon};
use gpui::{prelude::*, *};
use resona_audio::Kind;
use resona_dictation::PLATFORM;

#[cfg(all(test, windows))]
mod render_test;

impl Resona {
    pub(crate) fn recording_hint(&self, label: &'static str, kind: Kind, binding: &str) -> String {
        if kind != Kind::Meeting || self.shortcuts_reserved() {
            return label.into();
        }
        let keys = &self.profile.library.settings()["meetingKeys"];
        let Some(key) = keys[binding].as_str().filter(|v| !v.is_empty()) else {
            return label.into();
        };
        let shortcut = PLATFORM.label(
            &key.replace("Command", "Meta"),
            self.lang.t("Пробел", "Space"),
        );
        format!("{label} · {shortcut}")
    }

    pub(crate) fn recorder_modes(&self, floating: bool, cx: &Context<Self>) -> Option<Div> {
        let prefs = self.profile.library.settings();
        if prefs["meetingsEnabled"] == false || prefs["voiceNotesEnabled"] == false {
            return None;
        }
        let l = self.lang;
        let choice = self.source_kind();
        let id = if floating { "mini-mode" } else { "mode" };
        let modes = self.segments(id, 2, usize::from(choice == Kind::Note), cx);
        Some(
            modes
                .row(if floating { 14. } else { 8. })
                .min_w_0()
                .when(floating, |d| d.flex_1().rounded_full())
                .when(!floating, |d| d.w_full())
                .children([false, true].map(|note| {
                    let name = if note {
                        l.t("Заметка", "Note")
                    } else {
                        l.t("Встреча", "Meeting")
                    };
                    modes
                        .button(usize::from(note), name, |app, index, cx| {
                            app.recording_note = index == 1;
                            app.close_audio_sources(cx);
                            cx.notify();
                        })
                        .flex_1()
                        .aria_description(l.t("Режим записи", "Recording mode"))
                        .when(floating, |d| d.rounded_full().text_size(px(12.)))
                })),
        )
    }

    pub(crate) fn recorder_panel(&self, cx: &Context<Self>) -> Div {
        use crate::compact::SidebarRecorder;
        let prefs = self.profile.library.settings();
        let idle = px(
            if prefs["meetingsEnabled"] != false && prefs["voiceNotesEnabled"] != false {
                74.
            } else {
                34.
            },
        );
        let (body, target) = if let Some(editor) = self.recording_sidebar(cx) {
            (editor, self.recording_sidebar_height())
        } else if self.is_dictating() {
            (self.sidebar_dictation(cx), px(74.))
        } else {
            let modes = self
                .media
                .active
                .is_none()
                .then(|| self.recorder_modes(false, cx))
                .flatten();
            let height = if modes.is_some() { idle } else { px(34.) };
            let panel = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(modes)
                .child(self.recorder_controls(cx));
            (panel, height)
        };
        div().w_full().child(SidebarRecorder {
            body,
            target,
            idle,
            meter: self.compact.last_meter(),
            lang: self.lang,
            palette: self.palette,
        })
    }

    fn sidebar_dictation(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let state = self.dictation_indicator();
        let starting = state.is_none_or(|s| s.phase == IndicatorPhase::Starting);
        let paused = self.recording_state() == Some(true);
        let label = if starting {
            l.t("Подключение", "Connecting")
        } else if paused {
            l.t("На паузе", "Paused")
        } else if state.is_some_and(|s| s.hands_free) {
            l.t("Без рук", "Hands-free")
        } else {
            l.t("Диктовка", "Dictation")
        };
        let (pause, glyph) = if paused {
            (
                l.t("Продолжить", "Resume"),
                include_bytes!("../../art/Play.svg").as_slice(),
            )
        } else {
            (
                l.t("Пауза", "Pause"),
                include_bytes!("../../art/Pause.svg").as_slice(),
            )
        };
        let stop = l.t("Остановить и сохранить", "Stop and save");
        let levels = state.map_or([1; 17], |s| s.levels);
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.))
                    .gap(px(7.))
                    .px(px(5.))
                    .text_size(px(12.))
                    .child(
                        icon(include_bytes!("../../art/AudioLines.svg"), 16.).text_color(p.muted),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .text_color(p.muted)
                            .child(time(state.map_or(0., |s| s.elapsed))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.))
                    .gap(px(6.))
                    .child(crate::compact::waveform::dictation(
                        "sidebar-dictation-wave",
                        levels,
                        p.muted,
                        paused,
                    ))
                    .child(
                        p.button("dictation-pause", pause)
                            .tooltip(crate::appearance::hint(pause, p))
                            .size(px(34.))
                            .flex_none()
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
                        p.control("dictation-stop", stop)
                            .tooltip(crate::appearance::hint(stop, p))
                            .size(px(34.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(0xf04450))
                            .hover(|d| d.bg(rgb(0xde2736)))
                            .child(div().size(px(13.)).rounded(px(2.)).bg(white()))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.stop_dictation();
                                cx.notify();
                            })),
                    ),
            )
    }
}
