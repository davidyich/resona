pub(super) mod cleanup;
mod cleanup_settings;
pub(super) mod engine;
mod indicator;
mod settings;

use crate::{Phase, Resona, media::helper, workspace::Page};
use gpui::{Context, Window};
pub(crate) use indicator::{Indicator, IndicatorPhase, OverlayCommand};
use resona_dictation::{Action, Event, Insertion, Issue, Keys, MeetingKeys, PLATFORM, Target};
use serde_json::Value;
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(crate) enum Submission {
    Focused {
        target: Target,
        mode: Insertion,
    },
    #[cfg(all(test, windows))]
    Rejected(std::sync::mpsc::Sender<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Editing {
    Hold,
    HandsFree,
    Meeting(usize),
}

#[derive(Clone, PartialEq, Eq)]
struct Bindings {
    hold: String,
    hands_free: String,
    listen: bool,
    meeting: [String; 3],
    enabled: bool,
}

const MEETING_KEYS: [&str; 3] = ["start", "pause", "stop"];

impl Bindings {
    fn read(settings: &Value) -> Self {
        let meeting = MEETING_KEYS.map(|name| {
            settings["meetingKeys"][name]
                .as_str()
                .unwrap_or("")
                .to_owned()
        });
        let hold = PLATFORM.initial_hold(
            &settings["hotkey"],
            settings["handsFreeHotkey"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
        );
        let hands_free = PLATFORM.initial_hands_free(
            &settings["handsFreeHotkey"],
            &hold,
            &meeting.each_ref().map(String::as_str),
        );
        Self {
            hold,
            hands_free,
            meeting,
            listen: settings["listen"] == true,
            enabled: settings["meetingsEnabled"] != false,
        }
    }

    fn watches(&self) -> bool {
        self.listen || self.enabled && self.meeting.iter().any(|key| !key.is_empty())
    }
}

pub struct Dictation {
    keys: Keys,
    meetings: MeetingKeys,
    active: Option<Bindings>,
    editing: Option<Editing>,
    native_capture: bool,
    capture_deadline: Option<Instant>,
    reserved: bool,
    next_probe: Option<Instant>,
    polling: bool,
    indicator: Option<indicator::Display>,
    cleanup: Option<cleanup_settings::Form>,
    serial: u64,
}

impl Default for Dictation {
    fn default() -> Self {
        Self {
            keys: Keys::new(helper("keys").unwrap_or_default()),
            meetings: MeetingKeys::default(),
            active: None,
            editing: None,
            native_capture: false,
            capture_deadline: None,
            reserved: false,
            next_probe: None,
            polling: false,
            indicator: None,
            cleanup: None,
            serial: 0,
        }
    }
}

fn running(owner: &crate::Profile) -> bool {
    let profile = owner.path();
    if !cfg!(feature = "test-channel") || cfg!(test) {
        return false;
    }
    let Some(parent) = profile.parent() else {
        return false;
    };
    let stable = parent.join("Resona");
    if stable == profile {
        return false;
    }
    let active = |path: &Path| {
        crate::profile::native_owner(path) || resona_dictation::regular_instance(path)
    };
    active(&stable)
        || crate::profile::electron_import_profile(owner.explicit_profile)
            .is_some_and(|path| path != stable && path != profile && active(&path))
}

impl Resona {
    pub(crate) fn init_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(window, |app, win, cx| {
            if win.is_window_active() {
                app.refresh_voice_mics(cx);
            } else if app.dictation.editing.is_some() {
                app.end_key_capture(cx);
            }
        })
        .detach();
        self.refresh_dictation(cx);
    }

    pub(crate) fn shortcut_ready(&self) -> bool {
        self.dictation.keys.ready()
    }

    // Probing shortcuts runs in a separate process. A successful probe
    // doesn't revive a listener that exited with unchanged bindings.
    pub(crate) fn retry_shortcut_listener(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_ready() || self.shortcuts_reserved() || self.dictation.editing.is_some() {
            return;
        }
        self.dictation.keys.stop();
        self.dictation.active = None;
        self.refresh_dictation(cx);
    }

    pub(crate) fn shortcuts_reserved(&self) -> bool {
        self.dictation.reserved
    }

    pub(crate) fn start_trial_dictation(&mut self, cx: &mut Context<Self>) {
        self.capture_dictation(None, true, cx);
    }

    fn priority(&mut self, active: bool) {
        if active == self.dictation.reserved {
            return;
        }
        self.dictation.reserved = active;
        if active {
            self.revoke_target();
            self.dictation.editing = None;
            self.dictation.native_capture = false;
            self.dictation.capture_deadline = None;
        }
        let meetings = self.dictation.meetings.reserve(active);
        let keys = self.dictation.keys.reserve(active);
        if let Err(e) = meetings.and(keys) {
            self.error = Some(e.to_string());
        }
    }

    fn effective_bindings(&self) -> Bindings {
        let prefs = self.profile.library.settings();
        let mut keys = Bindings::read(prefs);
        let allowed =
            !cfg!(test) && !self.profile.library.is_preview() && self.profile.library.is_writable();
        let setup = matches!(self.phase, Phase::Guide(_));
        let library = self.phase == Phase::Library && prefs["onboarded"] == true;
        keys.listen &= allowed && (setup || (library && prefs["modelsReviewed"] == true));
        keys.enabled &= allowed && library;
        keys
    }

    pub(crate) fn refresh_dictation(&mut self, cx: &mut Context<Self>) {
        self.refresh_voice(cx);
        self.refresh_cleanup(cx);
        if self.dictation.editing.is_some()
            && self.phase == Phase::Library
            && (self.page != Page::Settings || self.settings_tab != crate::settings::Tab::System)
        {
            self.end_key_capture(cx);
        }
        let next = self.effective_bindings();
        if self.dictation.active.as_ref() != Some(&next) {
            self.priority(next.watches() && running(&self.profile));
            let meeting = self
                .dictation
                .meetings
                .configure(next.enabled, next.meeting.each_ref().map(String::as_str));
            let keys = self.dictation.keys.configure(
                next.listen && (self.dictation.editing.is_none() || self.dictation.native_capture),
                &next.hold,
                &next.hands_free,
            );
            if let Err(e) = meeting.and(keys) {
                self.error = Some(e.to_string());
            }
            self.dictation.active = Some(next);
        }
        if !self.dictation.polling && self.dictation_running() {
            self.dictation.polling = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    let Ok(true) = this.update(cx, |app, cx| {
                        app.poll_dictation(cx);
                        app.dictation.polling = app.dictation_running();
                        app.dictation.polling
                    }) else {
                        break;
                    };
                }
            })
            .detach();
        }
    }

    fn dictation_running(&self) -> bool {
        self.dictation
            .active
            .as_ref()
            .is_some_and(Bindings::watches)
            || self.dictation.editing.is_some()
            || self.dictation.indicator.is_some()
    }

    fn poll_dictation(&mut self, cx: &mut Context<Self>) {
        if self
            .dictation
            .capture_deadline
            .is_some_and(|t| Instant::now() >= t)
        {
            self.end_key_capture(cx);
        }
        if cfg!(feature = "test-channel")
            && self
                .dictation
                .active
                .as_ref()
                .is_some_and(Bindings::watches)
            && self
                .dictation
                .next_probe
                .is_none_or(|t| Instant::now() >= t)
        {
            self.dictation.next_probe = Some(Instant::now() + Duration::from_secs(1));
            let active = running(&self.profile);
            if active != self.dictation.reserved {
                self.priority(active);
                cx.notify();
            }
        }
        for action in self.dictation.meetings.poll() {
            if !self.shortcuts_reserved() {
                self.meeting_shortcut(action, cx);
            }
        }
        for event in self.dictation.keys.poll() {
            let current = self.is_dictating().then(|| {
                self.dictation
                    .indicator
                    .as_ref()
                    .is_some_and(|s| s.hands_free)
            });
            match event.action(current) {
                Action::Start { target, hands_free } if !self.shortcuts_reserved() => {
                    let mode =
                        if self.profile.library.settings()["dictationInsertion"] == "animated" {
                            Insertion::Animated
                        } else {
                            Insertion::Instant
                        };
                    let submit = (self.phase == Phase::Library)
                        .then_some(Submission::Focused { target, mode });
                    self.capture_dictation(submit, hands_free, cx);
                }
                Action::HandsFree => {
                    if let Some(display) = &mut self.dictation.indicator {
                        display.hands_free = true;
                    }
                }
                Action::Stop => self.stop_dictation(),
                Action::Status(Event::Captured(value)) => self.complete_capture(value, cx),
                Action::Status(Event::Denied(issue)) => {
                    self.error = Some(
                        match issue {
                            Issue::Input => self.lang.t(
                                "Разрешите мониторинг ввода в настройках системы.",
                                "Allow Input Monitoring in System Settings.",
                            ),
                            Issue::Accessibility => self.lang.t(
                                "Разрешите универсальный доступ в настройках системы.",
                                "Allow Accessibility in System Settings.",
                            ),
                            Issue::Failed => self.lang.t(
                                "Клавиши не запустились. Повторите проверку.",
                                "Shortcut unavailable. Retry the check.",
                            ),
                        }
                        .into(),
                    )
                }
                Action::Status(Event::Miss) => self.missed_insertion(),
                _ => {}
            }
            cx.notify();
        }
        if self
            .dictation
            .indicator
            .as_ref()
            .is_some_and(|s| s.dismiss.is_some_and(|end| Instant::now() >= end))
        {
            self.dictation.indicator = None;
            cx.notify();
        }
    }

    pub(crate) fn insert_dictation(&mut self, submit: Submission, text: &str) {
        let inserted = match submit {
            Submission::Focused { target, mode } => {
                !cfg!(test)
                    && self.phase == Phase::Library
                    && self.profile.library.settings()["listen"] == true
                    && self.dictation.keys.insert(target, mode, text).is_ok()
            }
            #[cfg(all(test, windows))]
            Submission::Rejected(receiver) => {
                let _ = receiver.send(text.to_owned());
                false
            }
        };
        if !inserted {
            self.missed_insertion();
        }
    }

    fn missed_insertion(&mut self) {
        self.error = Some(
            self.lang
                .t(
                    "Фокус изменился или вставка недоступна. Текст сохранён в диктовках.",
                    "Focus changed or insertion is unavailable. The text was saved in Dictations.",
                )
                .into(),
        );
    }
}
