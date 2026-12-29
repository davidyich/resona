//! Test-channel only. Retain the last successful recognition, never its title,
//! file paths, text or samples. The native recognizer runs in this process.
use super::Resona;
use crate::{Language, Palette, appearance::hint, player::time};
use gpui::{prelude::*, *};
use resona_audio::speech::{Backend, Measurement};
use std::sync::Arc;

#[cfg(all(test, windows))]
mod test;

pub(super) struct Meeting {
    pub duration_ms: f64,
    pub elapsed_ms: f64,
    pub measured: Measurement,
}

fn format_seconds(ms: f64, l: Language) -> String {
    let value = format!("{:.2}", ms / 1000.);
    let value = value.trim_end_matches('0').trim_end_matches('.');
    match l {
        Language::Ru => format!("{} с", value.replace('.', ",")),
        Language::Es | Language::Pt => format!("{} s", value.replace('.', ",")),
        Language::En => format!("{value} s"),
        Language::Zh => format!("{value} 秒"),
    }
}

impl Meeting {
    fn elapsed(&self, l: Language) -> String {
        let duration = format_seconds(self.elapsed_ms, l);
        let clip = time(self.duration_ms);
        match l {
            Language::Ru => format!("{clip} за {duration}"),
            Language::En => format!("{clip} in {duration}"),
            Language::Es => format!("{clip} en {duration}"),
            Language::Pt => format!("{clip} em {duration}"),
            Language::Zh => format!("{clip} 用时 {duration}"),
        }
    }

    fn details(&self, l: Language) -> String {
        let stats = &self.measured;
        let seconds = |ms| format_seconds(ms, l);
        let mut lines = Vec::with_capacity(9);
        if stats.vad_ms > 0. {
            lines.push(format!(
                "{} · {}",
                l.t("Поиск речи", "Speech detection"),
                seconds(stats.vad_ms)
            ));
        }
        if let Some(backend) = stats.separation_backend {
            lines.push(format!(
                "{} ({backend}) · {}",
                l.t("Разделение голосов", "Speaker separation"),
                seconds(stats.separation_ms)
            ));
        }
        lines.push(format!(
            "{} · {}",
            l.t("Распознавание", "Recognition"),
            seconds(stats.recognize_ms)
        ));
        lines.push(format!(
            "{} · {}",
            l.t("Фрагментов одновременно", "Peak parallel fragments"),
            stats.parallel
        ));
        lines.push(
            l.t("Суммарно по фрагментам", "Totals across fragments")
                .into(),
        );
        lines.push(format!(
            "{} · {}",
            l.t("Кодирование", "Encoding"),
            seconds(stats.encode_ms)
        ));
        lines.push(format!(
            "{} · {}",
            l.t("Декодирование", "Decoding"),
            seconds(stats.decode_ms)
        ));
        let rss = (stats.peak_rss() as f64 / 1048576.).round();
        lines.push(match (l, rss == 0.) {
            (_, true) => l
                .t("Данные о памяти недоступны", "Memory usage unavailable")
                .into(),
            (Language::Ru, false) => format!("Память распознавания до {rss} МиБ"),
            (Language::En, false) => format!("Recognizer memory up to {rss} MiB"),
            (Language::Es, false) => format!("Memoria del reconocedor de voz hasta {rss} MiB"),
            (Language::Pt, false) => format!("Memória do reconhecedor de voz até {rss} MiB"),
            (Language::Zh, false) => format!("语音识别内存峰值 {rss} MiB"),
        });
        lines.push(
            l.t("Этапы могут идти параллельно.", "Stages can overlap.")
                .into(),
        );
        lines.join("\n")
    }
}

#[derive(IntoElement)]
struct StatsRow {
    window: WindowId,
    lang: Language,
    palette: Palette,
    last: Arc<Meeting>,
}

impl RenderOnce for StatsRow {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        if win.window_handle().window_id() != self.window {
            return div();
        }
        let p = self.palette;
        let l = self.lang;
        let title = l.t(
            "Последняя расшифровка GigaAM v4",
            "Last GigaAM v4 transcription",
        );
        let devices = self.last.measured.devices.join(" → ");
        let fallback = self.last.measured.fallback.map(|source| match source {
            Backend::Cuda => l.t("CUDA недоступна", "CUDA unavailable"),
            _ => l.t("Использован резервный режим", "Fallback used"),
        });
        let elapsed = self.last.elapsed(l);
        let details = self.last.details(l);
        div()
            .flex()
            .gap(px(12.))
            .min_h(px(crate::settings::ACTION_HEIGHT))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(p.muted)
                    .child(
                        div()
                            .text_color(p.ink)
                            .mb(px(1.))
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(devices)
                    .children(fallback),
            )
            .child(
                div()
                    .id("last-gigaam-meeting")
                    .role(Role::Status)
                    .aria_label(format!("{elapsed} · {details}"))
                    .tab_index(0)
                    .font_features(crate::style::tabular_numbers())
                    .focus_visible(|s| s.underline())
                    .tooltip(hint(details, p))
                    .flex_none()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .whitespace_nowrap()
                    .child(elapsed),
            )
    }
}

impl Resona {
    pub(crate) fn last_meeting_stats(&self, window: WindowId) -> Option<impl IntoElement + use<>> {
        if !self.test_tools.is_library(window) || !crate::test_tools::test_identity(&self.profile) {
            return None;
        }
        Some(StatsRow {
            window,
            lang: self.lang,
            palette: self.palette,
            last: self.media.speech.last_meeting.clone()?,
        })
    }
}
