//! Device choices stay local until the replacement helper reports ready.
//! A one-off switch during a recording must not change the default input.
use super::{Active, Source, helper};
use crate::{Resona, style::icon};
use gpui::{prelude::*, *};
use resona_audio::{
    self as audio, Kind,
    capture::{
        Input,
        query::{self, Application, Microphone},
    },
};
use serde_json::json;
use std::sync::atomic::Ordering;

#[cfg(all(test, windows))]
mod render_test;

#[cfg(test)]
mod tests {
    use super::{Application, Kind, Selection};
    #[test]
    fn rechecks_identity_when_a_process_id_is_reused_and_preserves_input_order() {
        let app = |pid, name: &str| Application {
            pid,
            name: name.into(),
        };
        let old = app(11, "Music");
        let a = app(11, "Call");
        let b = app(12, "Call");
        let now = [a.clone(), b.clone()];
        let mut selection = Selection::default();
        selection.toggle(&b);
        selection.toggle(&old);
        assert!(!selection.valid(&now));
        selection.toggle(&a);
        assert!(selection.valid(&now));
        assert_eq!(selection.input().args(true), ["record", "both", "12,11"]);
        selection.toggle(&a);
        selection.toggle(&b);
        assert_eq!(selection.input().args(true), ["record", "both", "0"]);
        for invalid in [0, u32::MAX] {
            let bad = app(invalid, "Call");
            let mut selected = Selection::default();
            selected.toggle(&bad);
            assert!(!selected.valid(&[bad]));
        }
    }

    #[test]
    fn late_headset_advice_cannot_follow_another_input_or_recording() {
        let mut active = super::Active {
            id: "original".into(),
            control: Default::default(),
            live: true,
            elapsed: 0.,
            submit: None,
            input: Some(Selection {
                mic_id: "headset".into(),
                ..Default::default()
            }),
            kind: Kind::Meeting,
        };
        assert!(!active.matches_input("original", "headset"));
        active.control.ready.store(true, super::Ordering::Release);
        assert!(active.matches_input("original", "headset"));
        assert!(!active.matches_input("old", "headset"));
        assert!(!active.matches_input("original", "external"));
        active.input.as_mut().unwrap().mic = false;
        assert!(!active.matches_input("original", "headset"));
        active.input.as_mut().unwrap().mic = true;
        active.control.request(Selection::default()).unwrap();
        assert!(!active.matches_input("original", "headset"));
        active.control.acknowledge_switch();
        assert!(active.matches_input("original", "headset"));
        active.control.stop_at(std::time::Instant::now());
        assert!(!active.matches_input("original", "headset"));
    }

    #[test]
    fn notes_and_active_dictation_require_a_microphone() {
        let mut s = Selection {
            mic: false,
            ..Default::default()
        };
        assert!(s.accepts(Kind::Meeting, false));
        assert!(!s.accepts(Kind::Meeting, true));
        assert!(!s.accepts(Kind::Note, false));
        s.mic = true;
        s.mic_id = "usb1".into();
        assert!(s.accepts(Kind::Note, true));
        assert_eq!(s.input().args(false), ["record", "mic", "0", "usb1"]);
        assert!(!s.accepts(Kind::Dictation, false));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub apps: Vec<Application>,
    pub mic: bool,
    pub mic_id: String,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            mic: true,
            mic_id: String::new(),
        }
    }
}

impl Selection {
    pub fn input(&self) -> Input {
        Input {
            mic: self.mic,
            mic_id: self.mic_id.clone(),
            pids: self.apps.iter().map(|app| app.pid).collect(),
        }
    }

    pub fn description(&self) -> String {
        if self.apps.is_empty() {
            "Весь компьютер".into()
        } else {
            self.apps
                .iter()
                .map(|app| app.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        }
    }

    fn toggle(&mut self, app: &Application) {
        if let Some(i) = self.apps.iter().position(|v| v == app) {
            self.apps.remove(i);
        } else {
            self.apps.retain(|v| v.pid != app.pid);
            self.apps.push(app.clone());
        }
    }

    fn valid(&self, available: &[Application]) -> bool {
        !self.mic_id.contains('\0')
            && self.apps.iter().enumerate().all(|(i, app)| {
                (1..=0x7fff_ffff).contains(&app.pid)
                    && available.contains(app)
                    && !self.apps[..i].iter().any(|a| a.pid == app.pid)
            })
    }

    fn accepts(&self, kind: Kind, attached: bool) -> bool {
        match kind {
            Kind::Meeting => self.mic || !attached,
            Kind::Note => self.mic && self.apps.is_empty(),
            Kind::Dictation => false,
        }
    }
}

#[derive(Default)]
pub(super) struct Sources {
    default: Selection,
    serial: u64,
    starting: bool,
    #[cfg(windows)]
    pub(super) check_playback: bool,
    #[cfg(windows)]
    pub(super) playback_query: Option<Task<()>>,
    picker: Option<Picker>,
    #[cfg(test)]
    applications: Option<Vec<Application>>,
}

impl Sources {
    fn query_apps(
        &self,
    ) -> impl FnOnce() -> audio::Result<Vec<Application>> + Send + 'static + use<> {
        #[cfg(test)]
        let fixture = self.applications.clone();
        move || {
            #[cfg(test)]
            if let Some(apps) = fixture {
                return Ok(apps);
            }
            running_apps()
        }
    }

    pub fn starting(&self) -> bool {
        self.starting
    }
    pub fn dismiss(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.starting = false;
        self.picker = None;
    }
    pub fn dismiss_for(&mut self, id: &str) {
        if self.picker.as_ref().and_then(|p| p.id.as_deref()) == Some(id) {
            self.dismiss();
        }
    }
    /// Notes show an inline status beside the still-selected microphone.
    pub fn retry(&mut self, id: &str) -> bool {
        if let Some(p) = &mut self.picker
            && p.id.as_deref() == Some(id)
        {
            p.saving = false;
            p.failed = p.kind == Kind::Note;
            return p.failed;
        }
        false
    }
}

struct Picker {
    id: Option<String>,
    kind: Kind,
    next: Selection,
    apps: Option<Vec<Application>>,
    devices: Option<Vec<Microphone>>,
    loading: bool,
    loading_apps: bool,
    saving: bool,
    failed: bool,
    settings: bool,
    mic_trigger: FocusHandle,
    mic_options: Vec<FocusHandle>,
    mic_scroll: ScrollHandle,
    mic_scrollbar: crate::scrollbar::Scrollbar,
}

impl Picker {
    fn choosing_mic(&self) -> bool {
        !self.mic_options.is_empty()
    }

    fn focus_mic(&self, index: usize, win: &mut Window, cx: &mut App) {
        if let Some(option) = self.mic_options.get(index) {
            option.focus(win, cx);
            self.mic_scroll.scroll_to_item(index);
        }
    }

    fn show_mics(&mut self, count: usize, index: usize, win: &mut Window, cx: &mut App) {
        self.mic_options.resize_with(count, || cx.focus_handle());
        self.focus_mic(index, win, cx);
    }

    fn apps(&self) -> Vec<&Application> {
        let available = self.apps.as_deref().unwrap_or_default();
        available
            .iter()
            .chain(self.next.apps.iter().filter(|a| !available.contains(a)))
            .collect()
    }
    fn selected_device_missing(&self) -> bool {
        self.next.mic
            && !self.next.mic_id.is_empty()
            && self
                .devices
                .as_ref()
                .is_some_and(|devices| !devices.iter().any(|d| d.id == self.next.mic_id))
    }
}

impl Active {
    // An inventory reply may arrive after Stop, a device change or another recording.
    #[cfg(any(windows, test))]
    fn matches_input(&self, recording: &str, mic: &str) -> bool {
        self.live
            && self.id == recording
            && self.switchable()
            && self
                .input
                .as_ref()
                .is_some_and(|s| s.mic && s.mic_id == mic)
    }

    fn switchable(&self) -> bool {
        self.input.is_some()
            && self.control.ready.load(Ordering::Acquire)
            && !self.control.stop.load(Ordering::Acquire)
            && !self.control.switching.load(Ordering::Acquire)
    }
}

fn running_apps() -> audio::Result<Vec<Application>> {
    if cfg!(test) {
        return Err(audio::Error::Unavailable);
    }
    let mut list = query::applications(&helper("capture")?)?;
    list.sort_by_cached_key(|a| a.name.to_lowercase());
    Ok(list)
}

fn microphones() -> audio::Result<Vec<Microphone>> {
    if cfg!(test) {
        return Err(audio::Error::Unavailable);
    }
    query::microphones(&helper("capture")?)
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
    pub(crate) fn fixture_sources(&mut self, open: bool, cx: &mut Context<Self>) {
        self.media.sources.dismiss();
        if open {
            self.media.sources.picker = Some(Picker {
                id: None,
                kind: Kind::Meeting,
                next: Selection::default(),
                apps: Some(vec![
                    Application {
                        pid: 10,
                        name: "Call".into(),
                    },
                    Application {
                        pid: 20,
                        name: "Studio".into(),
                    },
                ]),
                devices: Some(vec![Microphone {
                    id: "USB".into(),
                    name: "USB microphone".into(),
                    ..Default::default()
                }]),
                loading: false,
                loading_apps: false,
                saving: false,
                failed: false,
                settings: false,
                mic_trigger: cx.focus_handle().tab_index(0),
                mic_options: Vec::new(),
                mic_scroll: ScrollHandle::new(),
                mic_scrollbar: Default::default(),
            });
        }
        cx.notify();
    }

    pub(crate) fn source_kind(&self) -> Kind {
        let prefs = self.profile.library.settings();
        self.media
            .active
            .as_ref()
            .filter(|a| a.live)
            .map(|a| a.kind)
            .unwrap_or(
                if prefs["meetingsEnabled"] == false
                    || self.recording_note && prefs["voiceNotesEnabled"] != false
                {
                    Kind::Note
                } else {
                    Kind::Meeting
                },
            )
    }
    fn preferred(&self, kind: Kind) -> Selection {
        let mut selected = if kind == Kind::Meeting {
            self.media.sources.default.clone()
        } else {
            Selection::default()
        };
        selected.mic_id = self.profile.library.settings()["micId"]
            .as_str()
            .unwrap_or_default()
            .into();
        selected
    }
    #[cfg(windows)]
    pub(super) fn check_headset(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) || !std::mem::take(&mut self.media.sources.check_playback) {
            return;
        }
        let Some(active) = self.media.active.as_ref().filter(|a| a.switchable()) else {
            return;
        };
        let Some(input) = active.input.as_ref().filter(|s| s.mic) else {
            return;
        };
        let id = active.id.clone();
        let requested = input.mic_id.clone();
        let devices = cx.background_spawn(async { microphones().ok() });
        let task = cx.spawn(async move |owner, cx| {
            let Some(devices) = devices.await else { return };
            if Microphone::playback_risk(&devices, &requested).is_none() {
                return;
            }
            let _ = owner.update(cx, |app, cx| {
                if !app.media.active.as_ref().is_some_and(|active| active.matches_input(&id, &requested)) {
                    return;
                }
                let message = if Microphone::has_alternative(&devices) {
                    app.lang.t(
                        "Если звук в наушниках ухудшился, выберите другой микрофон в источниках записи.",
                        "If headphone audio quality dropped, choose another microphone in the recording’s audio sources.",
                    )
                } else {
                    app.lang.t(
                        "Если звук в наушниках ухудшился, подключите отдельный микрофон или проверьте поддержку LE Audio в Windows.",
                        "If headphone audio quality dropped, connect a separate microphone or check LE Audio support in Windows.",
                    )
                };
                app.notify_user(message, cx);
            });
        });
        self.media.sources.playback_query = Some(task);
    }

    pub(crate) fn record(&mut self, cx: &mut Context<Self>) {
        if self.erase.busy()
            || self.imports_busy()
            || self.media.sources.starting
            || self.media.active.is_some()
            || self.is_dictating()
            || self.voice_check_in_progress(cx)
        {
            return;
        }
        let kind = self.source_kind();
        let prefs = self.profile.library.settings();
        if (kind == Kind::Note && prefs["voiceNotesEnabled"] == false)
            || (kind == Kind::Meeting && prefs["meetingsEnabled"] == false)
        {
            self.error = Some(
                self.lang
                    .t(
                        "Этот режим записи выключен в настройках функций.",
                        "This recording mode is disabled in Features settings.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let selected = self.preferred(kind);
        #[cfg(target_os = "macos")]
        if !self.require_inputs(
            kind == Kind::Note || selected.mic,
            kind == Kind::Meeting,
            cx,
        ) {
            return;
        }
        self.media.sources.dismiss();
        self.media.sources.starting = true;
        self.validate_source(
            selected,
            move |app, next, cx| {
                app.media.sources.starting = false;
                app.start_audio(kind, Source::Live(kind, next), None, false, cx);
            },
            cx,
        );
    }

    // A pid is reusable. Re-check the app name immediately before opening the
    // helper, off the audio thread so the current stream can keep draining.
    fn validate_source(
        &mut self,
        next: Selection,
        then: impl FnOnce(&mut Self, Selection, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if next.apps.is_empty() && !next.mic_id.contains('\0') {
            then(self, next, cx);
            return;
        }
        let serial = self.media.sources.serial;
        let query = self.media.sources.query_apps();
        let worker = cx.background_spawn(async move {
            query().is_ok_and(|list| next.valid(&list)).then_some(next)
        });
        cx.spawn(async move |this, cx| {
            let valid = worker.await;
            this.update(cx, |app, cx| {
                if app.media.sources.serial != serial {
                    return;
                }
                if let Some(next) = valid {
                    then(app, next, cx);
                } else {
                    app.media.sources.starting = false;
                    if let Some(p) = &mut app.media.sources.picker {
                        p.saving = false;
                    }
                    app.error = Some(
                        app.lang
                            .t(
                                "Источник недоступен. Выберите приложения заново.",
                                "An app is no longer available. Select audio sources again.",
                            )
                            .into(),
                    );
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn open_sources(&mut self, settings: bool, cx: &mut Context<Self>) {
        if self.media.sources.starting {
            return;
        }
        let kind = if settings {
            Kind::Note
        } else {
            self.source_kind()
        };
        let mut id = None;
        let mut next = self.preferred(kind);
        if !settings && let Some(active) = &self.media.active {
            if !active.switchable() {
                return;
            }
            id = Some(active.id.clone());
            next = active.input.clone().unwrap();
        }
        let sources = &mut self.media.sources;
        sources.dismiss();
        let serial = sources.serial;
        sources.picker = Some(Picker {
            id,
            kind,
            next,
            apps: None,
            devices: None,
            loading: true,
            loading_apps: kind == Kind::Meeting,
            saving: false,
            failed: false,
            settings,
            mic_trigger: cx.focus_handle().tab_index(0),
            mic_options: Vec::new(),
            mic_scroll: ScrollHandle::new(),
            mic_scrollbar: Default::default(),
        });
        // A slow microphone query must not hide a ready app list, or vice versa.
        if kind == Kind::Meeting {
            let query = sources.query_apps();
            let apps = cx.background_spawn(async move { query().ok() });
            cx.spawn(async move |this, cx| {
                let apps = apps.await;
                this.update(cx, |app, cx| {
                    let sources = &mut app.media.sources;
                    if sources.serial == serial
                        && let Some(picker) = &mut sources.picker
                        && picker.loading_apps
                    {
                        picker.apps = apps;
                        picker.loading_apps = false;
                        cx.notify();
                    }
                })
            })
            .detach_and_log_err(cx);
        }
        let devices = cx.background_spawn(async { microphones().ok() });
        cx.spawn(async move |this, cx| {
            let devices = devices.await;
            this.update(cx, |app, cx| {
                let sources = &mut app.media.sources;
                if sources.serial == serial
                    && let Some(picker) = &mut sources.picker
                    && picker.loading
                {
                    if picker.choosing_mic() {
                        // The list can already be open on the two built-in
                        // choices when the device query completes.
                        picker
                            .mic_options
                            .resize_with(2 + devices.as_ref().map_or(0, Vec::len), || {
                                cx.focus_handle()
                            });
                    }
                    picker.devices = devices;
                    picker.loading = false;
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn select_input(&mut self, note_mic: Option<&str>, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.media.sources.picker else {
            return;
        };
        if picker.saving {
            return;
        }
        let mut next = picker.next.clone();
        let kind = picker.kind;
        if let Some(mic_id) = note_mic {
            if next.mic_id == mic_id {
                self.close_audio_sources(cx);
                return;
            }
            // A note applies directly. Keep the checkmark on the working
            // microphone until we receive confirmation from its replacement.
            next.mic_id = mic_id.into();
        }
        picker.failed = false;
        if let Some(id) = picker.id.clone() {
            let Some(current) = self
                .media
                .active
                .as_ref()
                .filter(|active| active.id == id && active.kind == kind)
                .and_then(|active| active.input.as_ref())
            else {
                self.close_audio_sources(cx);
                return;
            };
            if !next.mic {
                // Disabling the mic does not select a different device, even
                // if another device was highlighted before choosing "none".
                next.mic_id.clone_from(&current.mic_id);
            }
            #[cfg(target_os = "macos")]
            if next.mic && !current.mic && !self.require_inputs(true, false, cx) {
                self.close_audio_sources(cx);
                return;
            }
            if !next.accepts(kind, self.media.attached_dictation().is_some()) {
                self.error = Some(
                    self.lang
                        .t(
                            "Для диктовки и голосовой заметки нужен микрофон.",
                            "Voice notes and dictation need a microphone.",
                        )
                        .into(),
                );
                cx.notify();
                return;
            }
            if let Some(p) = &mut self.media.sources.picker {
                p.saving = true;
            }
            self.validate_source(
                next,
                move |app, next, cx| {
                    let Some(active) = app
                        .media
                        .active
                        .as_ref()
                        .filter(|a| a.id == id && a.kind == kind && a.switchable())
                    else {
                        app.media.sources.dismiss_for(&id);
                        cx.notify();
                        return;
                    };
                    if active.input.as_ref() == Some(&next) {
                        app.media.sources.dismiss_for(&id);
                    } else if (!next.accepts(kind, app.media.attached_dictation().is_some())
                        || active.control.request(next).is_err())
                        && !app.media.sources.retry(&id)
                    {
                        app.error = Some(
                            app.lang
                                .t(
                                    "Проверьте выбранный источник звука.",
                                    "Check the selected audio source.",
                                )
                                .into(),
                        );
                    }
                    cx.notify();
                },
                cx,
            );
            return;
        }
        if next.mic
            && let Err(e) = self
                .profile
                .library
                .update_settings(json!({"micId":next.mic_id}))
        {
            if kind == Kind::Note {
                picker.failed = true;
            } else {
                self.error = Some(e.to_string());
            }
            cx.notify();
            return;
        }
        if kind == Kind::Meeting {
            self.media.sources.default = next;
        }
        self.close_audio_sources(cx);
    }

    pub(crate) fn audio_sources_open(&self) -> bool {
        self.media.sources.picker.is_some()
    }

    #[cfg(all(test, windows, feature = "gpu-probe"))]
    pub(crate) fn microphone_list_open(&self) -> bool {
        self.media
            .sources
            .picker
            .as_ref()
            .is_some_and(Picker::choosing_mic)
    }

    pub(crate) fn dismiss_audio_layer(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(p) = &mut self.media.sources.picker
            && p.choosing_mic()
        {
            p.mic_options.clear();
            p.mic_trigger.focus(win, cx);
            cx.notify();
            return true;
        }
        self.close_audio_sources(cx)
    }

    pub(crate) fn close_audio_sources(&mut self, cx: &mut Context<Self>) -> bool {
        if self.media.sources.picker.is_none() {
            return false;
        }
        self.media.sources.dismiss();
        cx.notify();
        true
    }

    pub(crate) fn microphone_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let caption = l.t(
            "Для встреч, заметок и диктовки",
            "For meetings, notes, and dictation",
        );
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .min_w(px(144.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(l.t("Микрофон", "Microphone"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(self.palette.muted)
                            .child(caption),
                    ),
            )
            .child(
                self.appearance.observe(
                    "voice-mic",
                    div()
                        .w(px(208.))
                        .min_w_0()
                        .max_w_full()
                        .flex_none()
                        .flex()
                        .child(self.settings_mic_picker(cx)),
                ),
            )
    }

    pub(crate) fn audio_source_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let kind = self.source_kind();
        let p = self.palette;
        let l = self.lang;
        let label = if kind == Kind::Meeting {
            l.t("Настроить звук встречи", "Configure meeting audio")
        } else {
            l.t("Выбрать микрофон", "Choose microphone")
        };
        let glyph = if kind == Kind::Meeting {
            include_bytes!("../../art/AudioLines.svg").as_slice()
        } else {
            include_bytes!("../../art/Mic.svg").as_slice()
        };
        let disabled = self.media.sources.starting
            || self.media.active.as_ref().is_some_and(|a| !a.switchable());
        p.control("input", label)
            .aria_expanded(self.source_menu_kind().is_some())
            .tooltip(crate::appearance::hint(label, p))
            .size(px(34.))
            .flex_none()
            .text_color(p.muted)
            .child(icon(glyph, 17.))
            .when(self.source_menu_kind().is_some(), |el| {
                el.bg(p.active).text_color(p.ink)
            })
            .when(disabled, |el| el.opacity(0.5))
            .when(!disabled, |el| {
                el.hover(|s| s.bg(p.field_hover()).text_color(p.ink))
                    .on_click(cx.listener(|app, _, _, cx| app.open_sources(false, cx)))
            })
    }

    pub(crate) fn audio_sources(&self, cx: &Context<Self>) -> Option<Div> {
        self.source_panel(None, cx)
    }

    pub(crate) fn source_menu_kind(&self) -> Option<Kind> {
        self.media
            .sources
            .picker
            .as_ref()
            .filter(|s| !s.settings)
            .map(|p| p.kind)
    }

    pub(crate) fn source_panel(
        &self,
        placement: Option<resona_platform::Island>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let s = self.media.sources.picker.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let meeting = s.kind == Kind::Meeting;
        let title = if meeting {
            l.t("Источники звука", "Audio sources")
        } else {
            l.t("Выбрать микрофон", "Choose microphone")
        };
        let done = l.t("Готово", "Done");
        let mut body = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(px(if meeting { 272. } else { 248. }))
            .rounded(px(16.))
            .p(px(6.))
            .bg(p.card)
            // Paint the edge on the filled surface; an opaque child covers
            // an inset shadow attached to the dialog wrapper.
            .when(placement.is_none(), |el| el.shadow(p.floating_shadow()))
            .when_some(placement, |el, rect| {
                el.h(px(rect.height as f32))
                    .overflow_hidden()
                    .shadow(vec![p.floating_edge()])
            })
            .occlude()
            .child(
                div()
                    .px(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        let hint = |text: &'static str| {
            div()
                .px(px(6.))
                .text_size(px(12.))
                .text_color(p.muted)
                .child(text)
        };
        if meeting {
            let entire = l.t("Весь компьютер", "Entire computer");
            let apps = s.apps();
            let missing = apps.is_empty();
            let list = div()
                .id("record-apps")
                .when(placement.is_some(), |el| el.flex_1().min_h_0())
                .pr(px(6.))
                .children(apps.iter().enumerate().map(|(index, app)| {
                    let checked = s.next.apps.contains(app);
                    let unavailable = s.apps.as_ref().is_some_and(|items| !items.contains(app));
                    let duplicate = apps
                        .iter()
                        .any(|other| app.name == other.name && app.pid != other.pid);
                    let app = (*app).clone();
                    let name = app.name.clone();
                    p.checkbox(
                        ("record-app", index),
                        name.clone(),
                        checked.into(),
                        !s.saving,
                    )
                    .when(!s.saving, |row| row.hover(|s| s.bg(p.active)))
                    .h(px(32.))
                    .w_full()
                    .px(px(6.))
                    .justify_start()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(unavailable, |el| {
                        el.child(hint(l.t("Недоступно", "Unavailable")))
                    })
                    .when(duplicate && !unavailable, |el| {
                        el.child(app.pid.to_string())
                    })
                    .when(!s.saving, |el| {
                        el.on_click(cx.listener(move |r, _, _, cx| {
                            if let Some(p) = &mut r.media.sources.picker {
                                p.next.toggle(&app);
                                cx.notify();
                            }
                        }))
                    })
                }))
                .when(missing, |el| {
                    el.child(hint(if s.loading_apps {
                        l.t("Загрузка…", "Loading…")
                    } else if s.apps.is_none() {
                        l.t("Не удалось получить список", "Could not load apps")
                    } else {
                        l.t("Нет открытых приложений", "No open apps")
                    }))
                });
            body = body
                .child(
                    p.button("record-system", entire)
                        .h(px(32.))
                        .px(px(6.))
                        .justify_start()
                        .aria_selected(s.next.apps.is_empty())
                        .child(
                            icon(include_bytes!("../../art/Monitor.svg"), 16.).text_color(p.muted),
                        )
                        .child(div().flex_1().child(entire))
                        .when(s.next.apps.is_empty(), |el| {
                            el.child(
                                icon(include_bytes!("../../art/Check.svg"), 15.)
                                    .text_color(p.accent),
                            )
                        })
                        .when(!s.saving, |el| {
                            el.on_click(cx.listener(|r, _, _, cx| {
                                if let Some(p) = &mut r.media.sources.picker {
                                    p.next.apps.clear();
                                    cx.notify();
                                }
                            }))
                        }),
                )
                .child(hint(l.t("Приложения", "Apps")))
                .child(crate::scrollbar::vertical(
                    "record-apps-scroll",
                    div()
                        .max_h(px(120.))
                        .when(placement.is_some(), |el| el.flex_1()),
                    list,
                    p.ink,
                ));
        }
        let mut choices = vec![(Some(""), l.t("Системный по умолчанию", "System default"))];
        if meeting {
            choices.push((
                None,
                l.t("Не использовать микрофон", "Do not use microphone"),
            ));
        }
        if let Some(devices) = &s.devices {
            choices.extend(
                devices
                    .iter()
                    .filter(|d| !d.id.is_empty() && !d.id.contains('\0'))
                    .map(|d| (Some(d.id.as_str()), d.name.as_str())),
            );
        }
        let count = choices.len();
        let selected_index = choices
            .iter()
            .position(|(key, _)| *key == s.next.mic.then_some(s.next.mic_id.as_str()));
        let current = selected_index
            .and_then(|index| choices.get(index))
            .map(|(_, name)| *name)
            .unwrap_or(l.t("Устройство недоступно", "Device unavailable"))
            .to_owned();
        let devices = div()
            .children(choices.into_iter().enumerate().map(|(i, (key, name))| {
                let selected = selected_index == Some(i);
                let key = key.map(str::to_owned);
                p.button(("record-mic", i), name.to_owned())
                    .role(Role::ListBoxOption)
                    .flex_none()
                    .h(px(32.))
                    .px(px(6.))
                    .w_full()
                    .justify_start()
                    .aria_selected(selected)
                    .when_some(s.mic_options.get(i), |el, focus| {
                        el.track_focus(focus).on_key_down(cx.listener(
                            move |app, ev: &KeyDownEvent, win, cx| {
                                let Some(picker) = &app.media.sources.picker else {
                                    return;
                                };
                                match ev.keystroke.key.as_str() {
                                    "escape" | "tab" => {
                                        app.dismiss_audio_layer(win, cx);
                                        if ev.keystroke.key == "tab" {
                                            if ev.keystroke.modifiers.shift {
                                                win.focus_prev(cx);
                                            } else {
                                                win.focus_next(cx);
                                            }
                                        }
                                    }
                                    "home" => picker.focus_mic(0, win, cx),
                                    "end" => picker.focus_mic(count - 1, win, cx),
                                    "up" => picker.focus_mic((i + count - 1) % count, win, cx),
                                    "down" => picker.focus_mic((i + 1) % count, win, cx),
                                    _ => return,
                                }
                                cx.stop_propagation();
                                cx.notify();
                            },
                        ))
                    })
                    .child(icon(include_bytes!("../../art/Mic.svg"), 15.).text_color(p.muted))
                    .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
                    .when(selected, |el| {
                        el.child(
                            icon(include_bytes!("../../art/Check.svg"), 15.).text_color(p.accent),
                        )
                    })
                    .when(!s.saving, |el| {
                        el.on_click(cx.listener(move |r, _, win, cx| {
                            if !meeting {
                                r.select_input(key.as_deref(), cx);
                            } else if let Some(p) = &mut r.media.sources.picker {
                                p.next.mic = key.is_some();
                                if let Some(id) = &key {
                                    p.next.mic_id.clone_from(id);
                                }
                                r.dismiss_audio_layer(win, cx);
                            }
                        }))
                    })
            }))
            .when(s.selected_device_missing(), |el| {
                el.child(hint(l.t("Устройство недоступно", "Device unavailable")))
            })
            .when(s.failed || s.devices.is_none(), |el| {
                el.child(hint(if s.failed {
                    l.t(
                        "Не удалось сохранить выбор",
                        "Could not save your selection",
                    )
                } else if s.loading {
                    l.t("Загрузка…", "Loading…")
                } else {
                    l.t("Не удалось получить список", "Could not load devices")
                }))
            });
        let devices = devices
            .id("record-mics")
            .role(Role::ListBox)
            .aria_label(l.t("Выбрать микрофон", "Choose microphone"));
        let devices = s
            .mic_scrollbar
            .wrap(div().max_h(px(238.)), devices, &s.mic_scroll, p.ink);
        body = if meeting {
            let glyph = if s.next.mic {
                include_bytes!("../../art/Mic.svg").as_slice()
            } else {
                include_bytes!("../../art/MicOff.svg").as_slice()
            };
            let parent = body.child(
                self.appearance.observe(
                    "source-menu-controls",
                    div()
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .mt_auto()
                        .child(
                            p.button("record-mic-menu", l.t("Микрофон", "Microphone"))
                                .track_focus(&s.mic_trigger)
                                .aria_expanded(s.choosing_mic())
                                .aria_value(current.clone())
                                .h(px(34.))
                                .flex_1()
                                .min_w_0()
                                .px(px(8.))
                                .bg(p.secondary)
                                .child(icon(glyph, 15.).text_color(p.muted))
                                .child(div().truncate().flex_1().min_w_0().child(
                                    if selected_index == Some(0) {
                                        l.t("По умолчанию", "System default").to_owned()
                                    } else {
                                        current
                                    },
                                ))
                                .child(crate::picker::chevron(s.choosing_mic(), p.muted))
                                .when(!s.saving, |el| {
                                    el.on_click(cx.listener(move |app, _, win, cx| {
                                        if let Some(p) = &mut app.media.sources.picker {
                                            p.show_mics(
                                                count,
                                                selected_index.unwrap_or(0),
                                                win,
                                                cx,
                                            );
                                            cx.notify();
                                        }
                                    }))
                                    .on_key_down(
                                        cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                                            let index = match ev.keystroke.key.as_str() {
                                                "up" => count - 1,
                                                "down" => 0,
                                                _ => return,
                                            };
                                            if let Some(p) = &mut app.media.sources.picker {
                                                p.show_mics(count, index, win, cx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }),
                                    )
                                }),
                        )
                        .child(
                            p.primary(p.control("record-input-save", done), !s.saving)
                                .h(px(34.))
                                .px(px(12.))
                                .child(if s.saving {
                                    l.t("Переключение…", "Switching…")
                                } else {
                                    done
                                })
                                .when(!s.saving, |el| {
                                    el.on_click(
                                        cx.listener(|app, _, _, cx| app.select_input(None, cx)),
                                    )
                                }),
                        ),
                ),
            );
            // Both native islands and regular popups keep the application
            // selection mounted. The device menu occupies no layout space.
            parent.when(s.choosing_mic(), |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .p(px(6.))
                        .pb(px(46.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|app, _, win, cx| {
                                app.dismiss_audio_layer(win, cx);
                                cx.stop_propagation();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_h_0()
                                .p(px(4.))
                                .rounded(px(12.))
                                // The native material in the compact window
                                // only blurs the desktop, not the parent list.
                                .bg(p.popup_surface(28.))
                                .shadow(p.floating_shadow())
                                .occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .map(|d| crate::motion::popup(d, "mic-options", 0., 1., 0.055))
                                .child(devices.min_h_0()),
                        ),
                )
            })
        } else {
            body.child(devices)
        };
        if let Some(rect) = placement {
            return Some(
                div()
                    .absolute()
                    .left(px(rect.left as f32))
                    .top(px(rect.top as f32))
                    .child(
                        div()
                            .id("mini-sources")
                            .map(|d| {
                                crate::motion::popup(
                                    d,
                                    "mini-menu",
                                    1.,
                                    if self.windows.below { 0. } else { 1. },
                                    crate::motion::ACCESSORY_SHRINK,
                                )
                            })
                            .role(Role::Dialog)
                            .aria_label(title)
                            .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                                app.dismiss_audio_layer(win, cx);
                            }))
                            .child(body),
                    ),
            );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .occlude()
                .when(s.settings, |el| el.items_center().justify_center())
                .when(!s.settings, |el| el.items_end().pl(px(12.)).pb(px(50.)))
                .child(crate::scrollbar::vertical(
                    "audio-source-popup-scroll",
                    div().max_h(relative(0.94)),
                    div()
                        .id("audio-source-popup")
                        .map(|d| crate::motion::popup(d, "audio-source-popup-motion", 0., 1., 0.05))
                        .role(Role::Dialog)
                        .aria_label(title)
                        .rounded(px(16.))
                        .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                            app.dismiss_audio_layer(win, cx);
                        }))
                        .child(body),
                    p.ink,
                )),
        )
    }
}
