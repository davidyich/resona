//! The accessory shares one transparent native window with the recorder. Its
//! own rounded region keeps the six-pixel gap clear of paint and material.
use super::{Island, Resona, surface};
use crate::style::spinner;
use crate::{
    appearance::hint,
    speech::status::{Stop, StopButton},
};
use gpui::{prelude::*, *};
use std::sync::Arc;

impl Resona {
    pub(crate) fn compact_target(&self) -> Option<Stop> {
        if self.recording_state().is_some() || self.compact.session.is_some() {
            return None;
        }
        if let Some((id, job)) = self.first_transcription(self.processing_dictation_id()) {
            return Some(Stop::Transcription(id.to_owned(), Arc::downgrade(job)));
        }
        let id = self.analysis_ids().next()?;
        Some(Stop::Analysis(id.to_owned(), self.analysis_token(id)?))
    }

    pub(super) fn compact_progress(&self, rect: Island, cx: &Context<Self>) -> Option<Div> {
        let target = self.compact_target()?;
        let p = self.palette;
        let l = self.lang;
        let (caption, description) = match &target {
            Stop::Transcription(id, _) => {
                let text = format!("{}%", self.transcription_percent(id).unwrap_or_default());
                let label = l.t("Расшифровка", "Transcribing");
                let description = format!("{label} {text}");
                (text, description)
            }
            Stop::Analysis(..) => {
                let text = l.t("Анализ", "Analysis");
                (text.to_owned(), text.to_owned())
            }
        };
        let dark = p.bg.l < 0.5;
        let ink: Hsla = if dark { rgb(0xf8f8fa) } else { rgb(0x202022) }.into();
        let fill: Hsla = match (dark, self.windows.glass) {
            (false, false) => rgb(0xffffff).into(),
            (true, false) => rgb(0x252525).into(),
            (false, true) => rgb(0xffffff).opacity(0.34).into(),
            (true, true) => rgb(0x181818).opacity(0.44).into(),
        };
        let stop = target.label(l);
        let button = p
            .control("mini-stop-job", stop)
            .size(px(24.))
            .rounded_full()
            .flex_none()
            .hover(move |s| s.bg(ink.opacity(0.09)))
            .tooltip(hint(stop, p))
            .on_click(cx.listener(move |app, _, _, cx| target.cancel(app, cx)));
        let body = surface(rect)
            .map(|d| {
                crate::motion::popup(
                    d,
                    "mini-progress",
                    0.5,
                    0.5,
                    crate::motion::ACCESSORY_SHRINK,
                )
            })
            .group("compact-progress")
            .flex()
            .items_center()
            .pl(px(2.))
            .pr(px(9.))
            .bg(fill)
            .shadow(vec![p.floating_edge()])
            .text_color(ink)
            .text_size(px(12.))
            .font_features(crate::style::tabular_numbers())
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .child(StopButton {
                key: "mini-stop-job-focus".into(),
                button,
                color: ink,
                group: "compact-progress",
                graphic: spinner(ink),
            })
            .child(
                div()
                    .id("mini-job-label")
                    .role(Role::Status)
                    .aria_label(description)
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .text_center()
                    .child(caption),
            );
        Some(self.appearance.observe("compact-progress", body))
    }
}
