//! Transient, non-modal feedback shared by the library and the welcome window.
use crate::{Language, Palette, Resona, style::icon};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

pub(crate) fn duration_setting(prefs: &serde_json::Value) -> &'static str {
    match prefs["notificationSeconds"].as_str() {
        Some("5") => "5",
        Some("20") => "20",
        _ => "10",
    }
}

#[derive(Clone, Copy)]
enum Clock {
    Running(Instant),
    Paused(Duration),
}

impl Clock {
    fn remaining(self, now: Instant) -> Duration {
        match self {
            Self::Running(deadline) => deadline.saturating_duration_since(now),
            Self::Paused(left) => left,
        }
    }

    fn set_paused(&mut self, pause: bool, now: Instant) {
        let left = self.remaining(now);
        *self = if pause {
            Self::Paused(left)
        } else {
            Self::Running(now + left)
        };
    }
}

// Only the counter wakes once per second. It never schedules a frame while paused.
struct Countdown {
    clock: Clock,
    tick: Option<Task<()>>,
}

struct Expired;
impl EventEmitter<Expired> for Countdown {}

impl Countdown {
    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.tick = None;
        let Clock::Running(deadline) = self.clock else {
            return;
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            cx.emit(Expired);
            return;
        }
        let fraction = Duration::from_nanos(left.subsec_nanos().into());
        let delay = if fraction.is_zero() {
            Duration::from_secs(1)
        } else {
            fraction
        };
        self.tick = Some(cx.spawn(async move |timer, cx| {
            cx.background_executor().timer(delay).await;
            let _ = timer.update(cx, |timer, cx| {
                timer.schedule(cx);
                cx.notify();
            });
        }));
    }
}

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let left = self.clock.remaining(Instant::now());
        div()
            .font_features(crate::style::tabular_numbers())
            .text_size(px(12.))
            .child(format!("{:.0}", left.as_secs_f64().ceil()))
    }
}

pub(crate) struct Notice {
    pub(crate) message: SharedString,
    alert: bool,
    counter: Entity<Countdown>,
    _expiry: Subscription,
}

pub(crate) trait Host: Sized + 'static {
    fn feedback(&mut self) -> (&mut Option<String>, &mut Option<Notice>);

    fn dismiss_notice(&mut self) -> bool {
        let (error, slot) = self.feedback();
        let Some(notice) = slot.take() else {
            return false;
        };
        if notice.alert && error.as_deref() == Some(notice.message.as_ref()) {
            *error = None;
        }
        true
    }

    fn show_notice(
        &mut self,
        message: SharedString,
        alert: bool,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        let counter = cx.new(|cx| {
            let mut countdown = Countdown {
                clock: Clock::Running(Instant::now() + duration),
                tick: None,
            };
            countdown.schedule(cx);
            countdown
        });
        let expiry = cx.subscribe(&counter, |app, counter, _: &Expired, cx| {
            if app
                .feedback()
                .1
                .as_ref()
                .is_some_and(|n| n.counter == counter)
            {
                app.dismiss_notice();
                cx.notify();
            }
        });
        *self.feedback().1 = Some(Notice {
            message,
            alert,
            counter,
            _expiry: expiry,
        });
    }

    fn notice_top(&self) -> Pixels {
        px(58.)
    }

    fn notice_overlay(
        &mut self,
        p: Palette,
        l: Language,
        width: Pixels,
        seconds: u64,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let top = self.notice_top();
        // Keep the underlying error available for inline edit rollback and batch imports.
        // Unrelated redraws must not restart its timer.
        let (error, slot) = self.feedback();
        if let Some(message) = error {
            if !slot
                .as_ref()
                .is_some_and(|n| n.alert && n.message.as_ref() == message.as_str())
            {
                let text = message.clone().into();
                self.show_notice(text, true, Duration::from_secs(seconds), cx);
            }
        } else if slot.as_ref().is_some_and(|n| n.alert) {
            *slot = None;
        }
        let notice = self.feedback().1.as_ref()?;
        let counter = notice.counter.clone();
        let close = l.t("Закрыть уведомление", "Dismiss notification");
        let bubble = div()
            .id("notification")
            .role(if notice.alert {
                Role::Alert
            } else {
                Role::Status
            })
            .aria_label(notice.message.clone())
            .occlude()
            .relative()
            .flex()
            .max_w(px(420.).min((width - px(32.)).max(px(0.))))
            .items_center()
            .gap(px(8.))
            .rounded(px(15.))
            .pl(px(14.))
            .pr(px(6.))
            .py(px(6.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .text_color(p.ink)
            .text_size(px(13.))
            .line_height(px(20.))
            .when(notice.alert, |row| {
                row.child(
                    icon(include_bytes!("../art/CircleAlert.svg"), 16.)
                        .flex_none()
                        .text_color(p.muted),
                )
            })
            .child(crate::scrollbar::vertical(
                ("notice-scroll", counter.entity_id()),
                div().relative().min_w_0().max_h(px(100.)),
                div()
                    .id("notice-text")
                    .max_h(px(100.))
                    .pr(px(6.))
                    .child(notice.message.clone()),
                p.ink,
            ))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(2.))
                    .items_center()
                    .text_color(p.muted)
                    .child(div().w(px(17.)).text_right().child(counter.clone()))
                    .child(l.t("с", "s")),
            )
            .on_hover(move |hovered, _, cx| {
                counter.update(cx, |counter, cx| {
                    counter.clock.set_paused(*hovered, Instant::now());
                    counter.schedule(cx);
                    cx.notify();
                });
            })
            .child(
                p.button("dismiss-notification", close)
                    .size(px(30.))
                    .flex_none()
                    .child(icon(include_bytes!("../art/X.svg"), 15.).text_color(p.muted))
                    .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dismiss_notice();
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(top)
                .flex()
                .justify_center()
                .child(crate::motion::enter_anchored("notice-in", bubble, -6.)),
        )
    }
}

impl Host for Resona {
    fn notice_top(&self) -> Pixels {
        if self.phase != crate::Phase::Library || self.current.is_some() {
            return px(58.);
        }
        match self.page {
            crate::Page::Settings => px(115.),
            crate::Page::Dictations => px(58.),
            _ => px(108.),
        }
    }

    fn feedback(&mut self) -> (&mut Option<String>, &mut Option<Notice>) {
        (&mut self.error, &mut self.notification)
    }
}

impl Resona {
    pub(crate) fn notice_seconds(&self) -> u64 {
        duration_setting(self.profile.library.settings())
            .parse()
            .unwrap_or(10)
    }

    pub(crate) fn notify_user(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        if self.error.is_none() {
            self.show_notice(
                message.into(),
                false,
                Duration::from_secs(self.notice_seconds()),
                cx,
            );
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn hovering_keeps_the_unspent_fraction_and_resumes_once() {
        let start = Instant::now();
        let mut clock = Clock::Running(start + Duration::from_secs(10));
        clock.set_paused(true, start + Duration::from_millis(3650));
        let later = start + Duration::from_secs(42);
        assert_eq!(clock.remaining(later), Duration::from_millis(6350));
        clock.set_paused(false, later);
        assert_eq!(
            clock.remaining(later + Duration::from_secs(6)),
            Duration::from_millis(350)
        );
        assert!(clock.remaining(later + Duration::from_secs(7)).is_zero());
    }
}
