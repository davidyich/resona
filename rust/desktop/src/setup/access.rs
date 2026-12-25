//! Device diagnostics use the selected microphone, never a saved recording.
use super::{Guide, Language, Menu, Phase, Resona, Signal, icon};
use crate::{
    Page,
    help::Help,
    media::helper,
    settings::{ACTION_HEIGHT, GROUP_GAP, Tab},
};
use gpui::{prelude::*, *};
use resona_audio::capture::query::{self, Probe, Source};
use resona_dictation::Issue;
#[cfg(any(test, target_os = "macos"))]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(super) use tests::exercise;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Field {
    Mic,
    System,
    Keys,
}

#[derive(Default)]
pub(super) struct Access {
    device: Option<String>,
    checked: bool,
    pub(super) checking: bool,
    pub(super) requesting: bool,
    keys: Option<Issue>,
    #[cfg(target_os = "macos")]
    pub(super) keys_granted: bool,
    granted: [bool; 2],
    #[cfg(target_os = "macos")]
    prompted: macos::Prompts,
    #[cfg(target_os = "macos")]
    mac_audio: Option<query::Access>,
    #[cfg(target_os = "macos")]
    repair: Option<macos::Repair>,
    #[cfg(target_os = "macos")]
    recheck: Option<Task<()>>,
}

impl Guide {
    #[cfg(any(target_os = "macos", test))]
    fn inputs_available(&self, mic: bool, system: bool, id: &str) -> bool {
        let (microphone, desktop) = self.observed(id);
        (!mic || self.access.granted[0] || microphone.ready())
            && (!system || self.access.granted[1] || desktop.ready())
    }

    fn observed(&self, id: &str) -> (Signal, Signal) {
        let mic = if self.access.device.as_deref().is_none_or(|old| old == id) {
            self.mic
        } else {
            Signal::Idle
        };
        (mic, self.system)
    }
    fn finish_probe(&mut self, device: String, result: Option<Probe>) {
        self.access.checking = false;
        self.access.device = Some(device);
        self.access.checked = true;
        self.mic = Signal::from_probe(true, result.as_ref());
        self.system = Signal::from_probe(false, result.as_ref());
    }
    fn message(&self, l: Language, id: &str) -> &'static str {
        let (mic, system) = self.observed(id);
        if !self.access.checked || self.access.checking || mic == Signal::Idle {
            l.t(
                "Скажите пару слов и включите музыку для проверки.",
                "Say a few words and play music to test.",
            )
        } else if !mic.ready() || !system.ready() {
            l.t(
                "Проверьте настройки недоступных устройств.",
                "Check the settings for unavailable devices.",
            )
        } else if system == Signal::Silent {
            l.t(
                "Звук приложений не обнаружен. Включите музыку или видео.",
                "No app audio detected. Play music or a video.",
            )
        } else if mic == Signal::Silent {
            l.t(
                "Голос не обнаружен. Скажите пару слов при проверке.",
                "No voice detected. Speak during the test.",
            )
        } else {
            l.t("Оба источника слышны.", "Both sources are audible.")
        }
    }
}

impl Resona {
    #[cfg(target_os = "macos")]
    pub(crate) fn require_inputs(
        &mut self,
        mic: bool,
        system: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.guide.inputs_available(mic, system, self.mic_id()) {
            return true;
        }
        let mic_missing = mic && !self.guide.inputs_available(true, false, self.mic_id());
        let system_missing = system && !self.guide.inputs_available(false, true, self.mic_id());
        if self.in_access_settings() {
            self.scrollbar.jump("home");
        }
        self.open_settings(Tab::System, cx);
        if self.in_access_settings() {
            self.error = Some(
                match (mic_missing, system_missing) {
                    (true, true) => self.lang.t(
                        "Чтобы начать запись, разрешите доступ к микрофону и системному звуку.",
                        "Allow microphone and system audio access to start recording.",
                    ),
                    (true, false) => self.lang.t(
                        "Проверьте доступ к микрофону и выберите доступное устройство.",
                        "Check microphone access and select an available device.",
                    ),
                    _ => self.lang.t(
                        "Чтобы записать встречу, разрешите доступ к системному звуку.",
                        "Allow system audio access to record the meeting.",
                    ),
                }
                .into(),
            );
            cx.notify();
        }
        false
    }

    #[cfg(target_os = "macos")]
    pub(super) fn prime_audio_access(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) || self.profile.explicit_profile || self.phase != Phase::Library {
            return;
        }
        let serial = self.guide.serial;
        let worker =
            cx.background_spawn(
                async move { helper("capture").and_then(|path| query::access(&path)) },
            );
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            this.update(cx, |app, cx| {
                if app.guide.serial == serial
                    && let Ok(state) = result
                {
                    app.guide.access.granted = [state.mic == "granted", state.system];
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn in_access_settings(&self) -> bool {
        self.phase == Phase::Library
            && self.page == Page::Settings
            && self.settings_tab == Tab::System
    }

    pub(crate) fn enter_access_settings(&mut self, cx: &mut Context<Self>) {
        self.guide.close_picker();
        if self.voice_settings_open() {
            self.refresh_voice_mics(cx);
            return;
        }
        if !self.in_access_settings() || self.guide.access.checking || self.guide.access.requesting
        {
            return;
        }
        self.guide.serial += 1;
        self.list_microphones(cx);
        #[cfg(target_os = "macos")]
        self.refresh_access_on_focus(cx);
    }

    pub(super) fn voice_settings_open(&self) -> bool {
        self.phase == Phase::Library
            && self.page == Page::Settings
            && self.settings_tab == Tab::Voice
    }

    pub(crate) fn refresh_voice_mics(&mut self, cx: &mut Context<Self>) {
        if self.voice_settings_open() && !self.guide.pending() {
            self.guide.serial += 1;
            self.list_microphones(cx);
        }
    }

    pub(crate) fn headset_hint(&self) -> Option<Stateful<Div>> {
        let devices = &self.guide.microphones;
        let id = if self.voice_settings_open() {
            self.voice_mic_id()
        } else {
            self.mic_id()
        };
        let risk = query::Microphone::playback_risk(devices, id)?;
        let l = self.lang;
        let reason =
            if risk == query::Playback::Limited {
                l.t("С микрофоном гарнитуры Windows может снизить качество звука в наушниках.",
                "Windows may reduce headphone audio quality when you use the headset microphone.")
            } else {
                l.t("Если при записи ухудшается звук в наушниках, проверьте выбор микрофона.",
                "If headphone audio quality drops during recording, check the selected microphone.")
            };
        let alternative = if query::Microphone::has_alternative(devices) {
            l.t(
                "Для стерео выберите другой микрофон в списке.",
                "For stereo playback, select a different microphone from the list.",
            )
        } else {
            l.t("Для стерео подключите отдельный микрофон или проверьте поддержку LE Audio в Windows.",
                "For stereo, connect a separate microphone or check LE Audio support in Windows.")
        };
        let label = format!("{reason} {alternative}");
        Some(
            div()
                .id("headset-playback-hint")
                .role(Role::Status)
                .aria_label(label.clone())
                .min_w_0()
                .flex_none()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(self.palette.muted)
                .child(label),
        )
    }

    pub(crate) fn settings_mic_picker(&self, cx: &Context<Self>) -> Div {
        let mut options = vec![(
            String::new(),
            self.lang
                .t("Системный по умолчанию", "System default")
                .to_owned(),
        )];
        options.extend(
            self.guide
                .microphones
                .iter()
                .map(|m| (m.id.clone(), m.name.clone())),
        );
        let selected = if self.voice_settings_open() {
            self.voice_mic_id()
        } else {
            self.mic_id()
        };
        self.setup_picker(Menu::Microphone, options, selected, cx)
    }

    pub(crate) fn access_disabled(&self) -> bool {
        self.guide.access.checking
            || self.guide.access.requesting
            || self.voice_blocked()
            || self.erase.busy()
            || self.storage.busy()
            || !self.profile.library.is_writable()
    }

    fn check_devices(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) || self.access_disabled() || !self.in_access_settings() {
            return;
        }
        self.guide.access.checking = true;
        self.guide.close_picker();
        let serial = self.guide.serial;
        let device = self.mic_id().to_owned();
        let worker = cx.background_spawn(async move {
            let result =
                helper("capture").and_then(|path| query::probe(&path, Source::Both, &device));
            (device, result)
        });
        cx.spawn(async move |this, cx| {
            let (device, result) = worker.await;
            this.update(cx, |app, cx| {
                if app.guide.serial != serial {
                    return;
                }
                app.guide.finish_probe(device, result.ok());
                if app.in_access_settings() {
                    app.list_microphones(cx);
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub(super) fn allow_device(&mut self, field: Field, cx: &mut Context<Self>) {
        if self.access_disabled() {
            return;
        }
        #[cfg(target_os = "macos")]
        self.mac_request(field, cx);
        #[cfg(not(target_os = "macos"))]
        match field {
            Field::Mic | Field::System => self.audio_panel(field == Field::Mic, cx),
            Field::Keys => {
                if cfg!(test) || self.shortcuts_reserved() {
                    return;
                }
                self.guide.access.requesting = true;
                let serial = self.guide.serial;
                let check = cx.background_spawn(async {
                    helper("keys")
                        .map_or(Some(Issue::Failed), |p| resona_dictation::probe(&p, false))
                });
                cx.spawn(async move |this, cx| {
                    let issue = check.await;
                    this.update(cx, |app, cx| {
                        if app.guide.serial != serial {
                            return;
                        }
                        app.guide.access.requesting = false;
                        app.guide.access.keys = issue;
                        if issue.is_none() {
                            app.retry_shortcut_listener(cx);
                        }
                        cx.notify();
                    })
                })
                .detach_and_log_err(cx);
                cx.notify();
            }
        }
    }

    fn access_row(&self, field: Field, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let state = &self.guide.access;
        let (mic, system) = self.guide.observed(self.mic_id());
        let keys = field == Field::Keys;
        let reserved = keys && self.shortcuts_reserved();
        let off = keys && self.profile.library.settings()["listen"] == false;
        let (key, title, description, art, signal, allowed): (_, _, _, &'static [u8], _, _) =
            match field {
                Field::Mic => (
                    "access-mic",
                    l.t("Микрофон", "Microphone"),
                    l.t("Ваш голос", "Your voice"),
                    include_bytes!("../../art/Mic.svg"),
                    mic,
                    state.granted[0],
                ),
                Field::System => (
                    "access-system",
                    l.t("Системный звук", "System audio"),
                    l.t(
                        "Звук приложений и собеседников",
                        "App audio and other voices",
                    ),
                    include_bytes!("access/Volume2.svg"),
                    system,
                    state.granted[1],
                ),
                Field::Keys => (
                    "access-keys",
                    if reserved {
                        l.t("Горячие клавиши", "Keyboard shortcuts")
                    } else {
                        l.t("Диктовка", "Dictation")
                    },
                    if reserved {
                        l.t("Сейчас сочетания клавиш работают в основной Resona. Когда вы выйдете из неё, они переключатся на Resona Test.","The regular Resona app is using the shortcuts. Quit it to use them in Resona Test.")
                    } else if off {
                        l.t("Включите диктовку ниже", "Enable dictation below")
                    } else if !self.shortcut_ready() && state.keys == Some(Issue::Input) {
                        l.t("Нужен мониторинг ввода", "Allow Input Monitoring")
                    } else if !self.shortcut_ready() && state.keys == Some(Issue::Accessibility) {
                        #[cfg(target_os = "macos")]
                        let label = self.mac_accessibility_label();
                        #[cfg(not(target_os = "macos"))]
                        let label = l.t("Универсальный доступ", "Accessibility");
                        label
                    } else if !self.shortcut_ready() && state.keys == Some(Issue::Failed) {
                        l.t(
                            "Не удалось запустить обработчик клавиш",
                            "The shortcut listener could not start",
                        )
                    } else {
                        l.t("Вставка текста", "Insert text")
                    },
                    include_bytes!("access/Keyboard.svg"),
                    if self.shortcut_ready() {
                        Signal::Detected
                    } else {
                        Signal::Idle
                    },
                    false,
                ),
            };
        let missing =
            !keys && !cfg!(target_os = "macos") && state.checked && signal == Signal::Missing;
        let hint = if missing {
            l.t("Недоступно", "Unavailable")
        } else {
            description
        };
        let chip = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(11.))
            .size(px(36.))
            .bg(p.accent.opacity(0.13))
            .child(icon(art, 20.).text_color(p.accent));
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(chip)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(p.muted)
                            .child(hint),
                    ),
            );
        if reserved {
            return row;
        }
        let status = div()
            .id((key, 0usize))
            .role(Role::Status)
            .flex()
            .items_center()
            .justify_end()
            .flex_none()
            .max_w(relative(0.46))
            .text_size(px(13.))
            .line_height(px(19.))
            .min_h(px(ACTION_HEIGHT))
            .text_color(p.muted)
            .gap(px(6.));
        let status = if off {
            status.child(l.t("Выключена", "Off"))
        } else if signal.ready() || allowed {
            let color = if p.ink.l > 0.5 {
                rgb(0x80dcaa)
            } else {
                rgb(0x147047)
            };
            let (label, image): (_, &'static [u8]) = if signal == Signal::Silent {
                (
                    l.t("Тишина", "Silent"),
                    include_bytes!("access/VolumeX.svg"),
                )
            } else {
                (
                    if keys {
                        l.t("Работает", "Working")
                    } else if signal == Signal::Detected {
                        l.t("Слышно", "Audio detected")
                    } else {
                        l.t("Доступ есть", "Allowed")
                    },
                    include_bytes!("../../art/Check.svg"),
                )
            };
            status
                .text_color(color)
                .child(icon(image, 15.).text_color(color))
                .child(label)
        } else if !cfg!(target_os = "macos") && !keys && !missing {
            status.child(l.t("Не проверено", "Not checked"))
        } else {
            let label = if missing {
                if field == Field::Mic {
                    l.t("Доступ к микрофону", "Microphone access")
                } else {
                    l.t("Настройки звука", "Sound settings")
                }
            } else if keys && state.keys == Some(Issue::Failed) {
                l.t("Проверить", "Check")
            } else if cfg!(target_os = "macos") {
                l.t("Разрешить", "Allow")
            } else {
                l.t("Настроить", "Set up")
            };
            let disabled = self.access_disabled();
            #[cfg(target_os = "macos")]
            let disabled =
                disabled || !self.mac_permissions_enabled() || self.mac_outside_applications();
            status.child(
                p.secondary_action(p.control((key, 1usize), label), !disabled)
                    .h(px(ACTION_HEIGHT))
                    .px(px(12.))
                    .child(label)
                    .when(!disabled, |b| {
                        b.on_click(cx.listener(move |app, _, _, cx| app.allow_device(field, cx)))
                    }),
            )
        };
        self.appearance.observe(key, row.child(status))
    }

    pub(crate) fn access_settings(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let disabled = self.access_disabled();
        let help = l.t("Настроить по шагам", "Step-by-step setup");
        let title = if cfg!(target_os = "macos") {
            l.t("Разрешения системы", "System permissions")
        } else {
            l.t("Проверка устройств", "Device check")
        };
        let check = if self.guide.access.checking {
            l.t("Проверяем", "Checking")
        } else {
            l.t("Проверить звук", "Check audio")
        };
        #[cfg(not(target_os = "macos"))]
        let location_notice = None;
        #[cfg(target_os = "macos")]
        let location_notice = self.mac_outside_applications().then_some(l.t(
            "Запустите Resona из «Программ».",
            "Open Resona from Applications.",
        ));
        let header = self.appearance.observe(
            "device-heading",
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .justify_between()
                .child(self.settings_heading(title, location_notice).flex_1())
                .child(
                    p.secondary_action(p.control("device-guide", help), !disabled)
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .flex_none()
                        .child(help)
                        .when(!disabled, |b| {
                            b.on_click(cx.listener(|app, _, win, cx| {
                                app.guide.close_picker();
                                app.show_support(Help::Setup, win, cx);
                            }))
                        }),
                ),
        );
        let group = self.display_group().flex_none().children(
            [Field::Mic, Field::System, Field::Keys].map(|field| self.access_row(field, cx)),
        );
        let indicator = self.appearance.observe(
            "device-check",
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .justify_between()
                .flex_none()
                .child(
                    div()
                        .id("device-hint")
                        .role(Role::Status)
                        .min_w_0()
                        .flex_1()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(p.muted)
                        .child(self.guide.message(l, self.mic_id())),
                )
                .child(
                    p.secondary_action(p.control("device-probe", check), !disabled)
                        .h(px(ACTION_HEIGHT))
                        .flex_none()
                        .px(px(12.))
                        .child(icon(include_bytes!("access/RefreshCw.svg"), 15.))
                        .child(check)
                        .when(!disabled, |b| {
                            b.on_click(cx.listener(|app, _, _, cx| app.check_devices(cx)))
                        }),
                ),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .flex_none()
            .child(header)
            .child(group)
            .when(cfg!(windows), |d| {
                d.child(
                    self.appearance.observe(
                        "device-picker",
                        div()
                            .flex()
                            .gap(px(10.))
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(l.t("Микрофон", "Microphone")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .w(relative(0.57))
                                    .max_w(px(246.))
                                    .child(self.settings_mic_picker(cx)),
                            ),
                    ),
                )
            })
            .children(self.headset_hint())
            .child(indicator)
    }
}
