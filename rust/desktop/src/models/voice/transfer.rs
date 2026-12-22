use super::{Kind, Language, Resona, controls::model_size, icon};
use crate::{models::Download, style::spinner};
use gpui::{prelude::*, *};
use std::sync::{Arc, atomic::Ordering};

fn rate(bytes: u64, l: Language) -> String {
    let size = if bytes >= 1_000_000 {
        model_size(bytes, l)
    } else {
        let n = format!("{:.1}", bytes as f64 / 1000.);
        let n = n.trim_end_matches(".0");
        let n = if l == Language::Ru {
            n.replace('.', ",")
        } else {
            n.to_owned()
        };
        format!("{n}\u{a0}{}", l.t("КБ", "KB"))
    };
    format!("{size}{}", l.t("/с", "/s"))
}

impl Resona {
    pub(super) fn transfer_control(
        &self,
        label: &'static str,
        job: &Arc<Download>,
        picker: Option<Kind>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let l = self.lang;
        let p = self.palette;
        let value = job.fraction();
        let stopping = job.cancel.load(Ordering::Acquire);
        let speed = job.speed.load(Ordering::Relaxed);
        let text = if stopping {
            l.t("Отменяем…", "Canceling…").to_owned()
        } else {
            format!("{}{}", (value * 100.).round() as u8, l.t("\u{a0}%", "%"))
        };
        let row = match picker {
            Some(Kind::Dictation) => "pending-dictation",
            Some(Kind::Meeting | Kind::Note) => "pending-meeting",
            None => "pending-local",
        };
        let task = Arc::downgrade(job);
        let cancel = format!(
            "{}{label}",
            l.t("Отменить загрузку ", "Cancel download of ")
        );
        let button = p
            .secondary_action(p.control("stop-transfer", cancel), !stopping)
            .size(px(26.))
            .flex_none()
            .rounded(px(5.))
            .child(icon(include_bytes!("../../../art/X.svg"), 15.))
            .when(!stopping, |b| {
                b.on_click(cx.listener(move |_, _, _, cx| {
                    if let Some(job) = task.upgrade() {
                        job.stop();
                        cx.notify();
                    }
                }))
            });
        let reading = div()
            .id("transfer-reading")
            .role(Role::ProgressIndicator)
            .aria_label(label)
            .aria_value(text.clone())
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .text_size(px(13.))
            .line_height(px(18.))
            .child(spinner(p.accent))
            .child(div().truncate().child(text))
            .when(picker.is_none() && speed > 0 && !stopping, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .child(rate(speed, l)),
                )
            });
        self.appearance
            .observe(
                row,
                self.setting_field(div())
                    .relative()
                    .flex()
                    .items_center()
                    .max_w_full()
                    .h(px(34.))
                    .gap(px(8.))
                    .pl(px(9.))
                    .pr(px(4.))
                    .rounded(px(9.))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(relative(value as f32))
                            .bg(p.accent.opacity(0.25)),
                    )
                    .child(reading)
                    .child(button),
            )
            .id(SharedString::from(format!("{row}-{label}")))
    }
}
