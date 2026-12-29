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
        let n = if matches!(l, Language::Ru | Language::Es | Language::Pt) {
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
            .secondary_action(p.control("stop-transfer", cancel.clone()), !stopping)
            .tooltip(crate::appearance::hint(cancel, p))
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
                    // The clip tracks progress, while its rounded child
                    // always spans the full control. Keep the zero-width
                    // track at 0% so the reading and cancel button stay put.
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(relative(value as f32))
                            .overflow_hidden()
                            .when(value > 0., |clip| {
                                clip.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top_0()
                                        .h_full()
                                        .w(relative(1. / value as f32))
                                        .rounded(px(9.))
                                        .bg(p.accent.opacity(0.25)),
                                )
                            }),
                    )
                    .child(reading)
                    .child(button),
            )
            .id(SharedString::from(format!("{row}-{label}")))
    }
}

#[cfg(all(test, target_os = "macos", feature = "gpu-probe"))]
#[::core::prelude::v1::test]
fn pending_downloads_keep_controls_at_zero_and_cancel_the_right_transfer() -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};
    struct Transfers(Entity<Resona>, [Arc<Download>; 2]);
    impl Render for Transfers {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |app, cx| {
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(8.))
                    .child(app.transfer_control("GigaAM", &self.1[0], Some(Kind::Meeting), cx))
                    .child(app.transfer_control("Parakeet", &self.1[1], Some(Kind::Dictation), cx))
            })
        }
    }
    let temp = tempfile::tempdir()?;
    let profile =
        crate::Profile::load_with_args([format!("--user-data-dir={}", temp.path().display())])?;
    let mut test = TestAppContext::single();
    test.update(crate::editor::init);
    let jobs = [Arc::new(Download::default()), Arc::new(Download::default())];
    jobs[1].publish(0.39, 0.);
    let tasks = jobs.clone();
    let win: AnyWindowHandle = test
        .open_window(size(px(480.), px(160.)), |win, cx| {
            Transfers(cx.new(|cx| Resona::new(profile, win, cx)), tasks)
        })
        .into();
    test.update(|cx| {
        win.update(cx, |view, win, cx| -> anyhow::Result<()> {
            let owner = view.downcast::<Transfers>().unwrap().read(cx).0.clone();
            win.draw(cx).clear(cx);
            for (i, row) in ["pending-meeting", "pending-dictation"]
                .into_iter()
                .enumerate()
            {
                let appearance = &owner.read(cx).appearance;
                let fill = appearance.observed_bounds(row, 0).context(row)?;
                let reading = appearance.observed_bounds(row, 1).context(row)?;
                let stop = appearance.observed_bounds(row, 2).context(row)?;
                ensure!((fill.size.width == px(0.)) == (i == 0));
                ensure!(fill.size.height == px(34.) && stop.size.height == px(26.));
                ensure!(reading.right() <= stop.left());
                if i == 1 {
                    let position = stop.center();
                    win.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button: MouseButton::Left,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position,
                            button: MouseButton::Left,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                }
            }
            ensure!(
                !jobs[0].cancel.load(Ordering::Acquire) && jobs[1].cancel.load(Ordering::Acquire)
            );
            Ok(())
        })
    })??;
    Ok(())
}
