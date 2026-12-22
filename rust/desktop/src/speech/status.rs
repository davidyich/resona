//! The main window footer excludes the entry already shown by the import queue.
use super::{Backend, Job, Resona};
#[cfg(all(test, windows))]
mod test;
use crate::{Language, appearance::hint};
use gpui::{prelude::*, *};
use resona_audio::speech::native::Device;
use std::{
    sync::{Arc, Weak, atomic::Ordering},
    time::Duration,
};

pub(super) enum Stage {
    Preparing,
    Active {
        compute: String,
        device: String,
        fallback: Option<Backend>,
    },
}

impl Stage {
    pub(super) fn active(requested: Backend, actual: Backend, device: &Device) -> Self {
        Self::Active {
            compute: if device.gpu {
                format!("{} + CPU", device.engine_label())
            } else {
                "CPU".into()
            },
            device: device.name.clone(),
            fallback: (requested != actual).then_some(requested),
        }
    }
}

pub(crate) enum Stop {
    Transcription(String, Weak<Job>),
    Analysis(String, Weak<()>),
}

impl Stop {
    pub(crate) fn label(&self, l: Language) -> &'static str {
        match self {
            Self::Transcription(..) => l.t("Остановить расшифровку", "Stop transcription"),
            Self::Analysis(..) => l.t("Остановить анализ", "Stop analysis"),
        }
    }

    pub(crate) fn cancel(&self, app: &mut Resona, cx: &mut Context<Resona>) {
        match self {
            Self::Transcription(id, job) => {
                if app
                    .transcription_job(id)
                    .is_some_and(|current| job.ptr_eq(&Arc::downgrade(current)))
                {
                    app.cancel_transcription(id);
                }
            }
            Self::Analysis(id, token) => {
                if app
                    .analysis_token(id)
                    .is_some_and(|current| token.ptr_eq(&current))
                {
                    app.cancel_analysis(id, cx);
                }
            }
        }
        cx.notify();
    }
}

struct Item {
    label: String,
    detail: String,
    stop: Option<Stop>,
}

impl Item {
    fn passive(label: String) -> Self {
        Self {
            detail: label.clone(),
            label,
            stop: None,
        }
    }

    fn transcription(l: Language, id: &str, title: &str, job: &Arc<Job>) -> Self {
        let stage = job.stage.lock().unwrap();
        let percent = job.progress.load(Ordering::Relaxed);
        let mut label = format!(
            "{} {percent}%",
            match stage.as_ref() {
                Some(Stage::Preparing) => l.t("Подготовка звука", "Preparing audio"),
                _ => l.t("Расшифровка", "Transcribing"),
            }
        );
        let mut parts = Vec::new();
        if let Some(Stage::Active {
            compute,
            device,
            fallback,
        }) = stage.as_ref()
        {
            label.push_str(" · ");
            label.push_str(compute);
            parts.push(device.as_str());
            if let Some(from) = fallback {
                parts.push(match from {
                    Backend::Cuda => l.t(
                        "CUDA недоступна, используем резервный режим",
                        "CUDA unavailable, using fallback",
                    ),
                    Backend::Vulkan => l.t(
                        "Vulkan не ответил, продолжаем на CPU",
                        "Vulkan failed, continuing on CPU",
                    ),
                    _ => l.t("Видеокарта недоступна", "No compatible GPU available"),
                });
            }
        }
        parts.push(title);
        parts.insert(0, &label);
        let detail = parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        Self {
            label,
            detail,
            stop: Some(Stop::Transcription(id.to_owned(), Arc::downgrade(job))),
        }
    }
}

fn bars(color: Hsla, progress: Option<f32>) -> Div {
    div()
        .size(px(13.))
        .relative()
        .children([6., 12., 9., 5.].into_iter().enumerate().map(|(i, h)| {
            let scale = progress.map_or(1., |progress| {
                let at = (progress + 0.8 - i as f32 * 0.11).fract();
                let phase = (1. - (at - 0.3).abs() / 0.3).max(0.);
                0.38 + 0.76 * (phase * std::f32::consts::FRAC_PI_2).sin().powi(2)
            });
            let height = 13. / 16. * h * scale;
            div()
                .absolute()
                .left(px(13. / 16. * (1. + i as f32 * 4.)))
                .top(px((13. - height) / 2.))
                .w(px(13. / 16. * 2.25))
                .h(px(height))
                .rounded_full()
                .bg(color)
        }))
}

fn pulse(i: usize, color: Hsla) -> AnyElement {
    if resona_platform::preferences::current().reduce_motion {
        return bars(color, None).into_any_element();
    }
    div()
        .size(px(13.))
        .with_animation(
            ("processing-pulse", i),
            Animation::new(Duration::from_secs(1)).repeat(),
            move |el, frame| el.child(bars(color, Some(frame))),
        )
        .into_any_element()
}

#[derive(IntoElement)]
pub(crate) struct StopButton {
    pub key: SharedString,
    pub button: Stateful<Div>,
    pub color: Hsla,
    pub group: &'static str,
    pub graphic: AnyElement,
}

impl RenderOnce for StopButton {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = win.use_keyed_state(self.key, cx, |_, cx| {
            cx.focus_handle().tab_index(0).tab_stop(true)
        });
        let handle = focus.read(cx);
        let focused = handle.is_focused(win);
        self.button
            .track_focus(handle)
            .relative()
            .child(
                div()
                    .absolute()
                    .top(px(5.5))
                    .left(px(5.5))
                    .size(px(13.))
                    .opacity(if focused { 0. } else { 1. })
                    .group_hover(self.group, |d| d.opacity(0.))
                    .child(self.graphic),
            )
            .child(
                div()
                    .size(px(9.))
                    .rounded(px(2.))
                    .bg(self.color)
                    .opacity(if focused { 1. } else { 0. })
                    .group_hover(self.group, |d| d.opacity(1.)),
            )
    }
}

impl Resona {
    fn processing_items(&self) -> Vec<Item> {
        let l = self.lang;
        let mut items = Vec::new();
        let imported = self.import_entry();
        let title = |id: &str| {
            self.profile
                .library
                .get(id)
                .map_or("", |e| e.title.as_str())
        };
        if let Some((id, job)) = self.first_transcription(imported) {
            items.push(Item::transcription(l, id, title(id), job));
        }
        for id in self.analysis_ids().filter(|id| Some(*id) != imported) {
            let label = l.t("Анализ с ИИ", "AI analysis");
            items.push(Item {
                label: label.into(),
                detail: format!("{label} · {}", title(id)),
                stop: self
                    .analysis_token(id)
                    .map(|token| Stop::Analysis(id.to_owned(), token)),
            });
        }
        if self.calendar.summary_busy() {
            items.push(Item::passive(
                l.t("Готовим выжимку", "Preparing summary").into(),
            ));
        }
        if let Some(percent) = self.download_percent() {
            items.push(Item::passive(format!(
                "{} {percent}%",
                l.t("Загрузка модели", "Model download")
            )));
        }
        items
    }

    pub(crate) fn processing_status(&self, width: Pixels, cx: &Context<Self>) -> Option<Div> {
        let jobs = self.processing_items();
        if jobs.is_empty() {
            return None;
        }
        let l = self.lang;
        let p = self.palette;
        let visible = if width < px(700.) { 1 } else { 2 };
        let more = jobs.len().saturating_sub(visible);
        let details = jobs
            .iter()
            .map(|s| s.detail.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let mut row = div().flex().flex_1().items_center().min_w_0().gap(px(8.));
        for (index, job) in jobs.into_iter().take(visible).enumerate() {
            let group = if index == 0 {
                "first-job"
            } else {
                "second-job"
            };
            let mut item = div()
                .group(group)
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(3.))
                .h(px(24.));
            if job.stop.is_none() {
                item = item.child(div().flex_none().child(pulse(index, p.accent)));
            }
            item = item.child(
                div()
                    .id(("processing-label", index))
                    .role(Role::Status)
                    .aria_label(job.detail.clone())
                    .tooltip(hint(job.detail, p))
                    .min_w_0()
                    .truncate()
                    .child(job.label),
            );
            if let Some(stop) = job.stop {
                let id = match &stop {
                    Stop::Transcription(id, _) | Stop::Analysis(id, _) => id,
                };
                let description = stop.label(l);
                let title = self
                    .profile
                    .library
                    .get(id)
                    .map_or(description.to_owned(), |e| {
                        format!("{description} · {}", e.title)
                    });
                let key = format!("processing-stop-{id}");
                let button = p
                    .button(SharedString::from(key.clone()), title.clone())
                    .tooltip(hint(title, p))
                    .size(px(24.))
                    .rounded(px(7.))
                    .flex_none()
                    .on_click(cx.listener(move |app, _, _, cx| stop.cancel(app, cx)));
                item = item.child(StopButton {
                    key: format!("{key}-focus").into(),
                    button,
                    color: p.ink,
                    group,
                    graphic: pulse(index, p.muted),
                });
            }
            row = row.child(self.appearance.observe(group, item));
        }
        row = row.when(more > 0, |row| {
            row.child(
                div()
                    .id("processing-more")
                    .flex_none()
                    .tooltip(hint(details, p))
                    .child(format!("+{more}")),
            )
        });
        Some(self.appearance.observe("processing-status", row))
    }
}
