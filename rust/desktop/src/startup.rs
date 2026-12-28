//! Login launch is local to this installation. Only the close preference is
//! stored with the library. Reading the OS state never restores registration.
use crate::{Profile, Resona, settings::ACTION_HEIGHT, style::Language};
use gpui::{prelude::*, *};
use resona_platform::startup::{Channel, Status};
use std::io;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use tests::exercise;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Isolated,
    Development,
    Unsupported,
    Error,
    Item(Status),
}

impl State {
    fn registered(self) -> bool {
        matches!(self,State::Item(item) if item.registered())
    }
    fn available(self) -> bool {
        matches!(self, Self::Item(_) | Self::Error)
    }
    fn needs_settings(self) -> bool {
        matches!(
            self,
            Self::Item(Status::RequiresApproval | Status::Blocked) | Self::Error
        )
    }
    fn description(self, l: Language) -> &'static str {
        match self {
            Self::Isolated => l.t(
                "Автозапуск недоступен для отдельного тестового профиля.",
                "Automatic startup is unavailable for an isolated test profile.",
            ),
            Self::Development => l.t(
                "Автозапуск доступен в установленном приложении.",
                "Automatic startup is available in the installed app.",
            ),
            Self::Unsupported => l.t(
                "Автозапуск недоступен в этой системе.",
                "Automatic startup is unavailable on this system.",
            ),
            Self::Item(Status::RequiresApproval) => l.t(
                "Разрешите Resona в «Основные → Объекты входа и расширения».",
                "Allow Resona in General → Login Items & Extensions.",
            ),
            Self::Item(Status::Blocked) => l.t(
                "Автозапуск отключён в Windows. Разрешите Resona в системных настройках.",
                "Windows has disabled automatic startup. Enable Resona in system settings.",
            ),
            Self::Error => l.t(
                "Не удалось проверить автозапуск. Проверьте системные настройки.",
                "Could not check automatic startup. Check system settings.",
            ),
            _ => l.t(
                "Применяется сразу и сохраняется только на этом компьютере.",
                "Applies immediately and is saved only on this computer.",
            ),
        }
    }
}

trait Backend {
    fn status(&self) -> io::Result<Status>;
    fn change(&self, enable: bool) -> io::Result<()>;
}

impl Backend for Channel {
    fn status(&self) -> io::Result<Status> {
        (*self).status()
    }
    fn change(&self, enable: bool) -> io::Result<()> {
        (*self).change(enable)
    }
}

struct Controller<B> {
    backend: B,
    state: State,
}

impl<B: Backend> Controller<B> {
    fn new(backend: B, isolated: bool, installed: bool, supported: bool) -> Self {
        let state = if isolated {
            State::Isolated
        } else if !installed {
            State::Development
        } else if !supported {
            State::Unsupported
        } else {
            State::Item(Status::Disabled)
        };
        let mut controller = Self { backend, state };
        controller.refresh();
        controller
    }
    fn refresh(&mut self) {
        if self.state.available() {
            self.state = match self.backend.status() {
                Ok(status) => State::Item(status),
                Err(err) if err.kind() == io::ErrorKind::Unsupported => State::Unsupported,
                Err(_) => State::Error,
            };
        }
    }
    fn set(&mut self, enable: bool, l: Language) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.state.available(),
            "{}",
            l.t(
                "Автозапуск доступен в установленном приложении с обычным профилем.",
                "Login launch is available in the installed app with its default profile."
            )
        );
        let applied = self.backend.change(enable);
        self.refresh();
        anyhow::ensure!(
            applied.is_ok(),
            "{}",
            l.t(
                "Не удалось изменить автозапуск. Проверьте системные настройки.",
                "Could not change login launch. Check system settings."
            )
        );
        anyhow::ensure!(
            matches!(self.state, State::Item(_)) && self.state.registered() == enable,
            "{}",
            l.t(
                "Система не применила настройку автозапуска. Проверьте системные настройки.",
                "The system did not apply the login launch setting. Check system settings."
            )
        );
        Ok(())
    }
    fn reset(&mut self, l: Language) -> anyhow::Result<()> {
        self.refresh();
        if self.state.registered() {
            self.set(false, l)?;
        }
        Ok(())
    }
}

pub(crate) struct Startup {
    controller: Controller<Channel>,
    window: WindowId,
}

impl Startup {
    pub(crate) fn new(profile: &Profile, window: &mut Window, cx: &mut Context<Resona>) -> Self {
        let channel = if cfg!(feature = "test-channel") {
            Channel::Test
        } else {
            Channel::Stable
        };
        let controller = Controller::new(
            channel,
            profile.explicit_profile,
            cfg!(feature = "installed") && !cfg!(test),
            cfg!(any(windows, target_os = "macos")),
        );
        let id = window.window_handle().window_id();
        cx.observe_window_activation(window, move |app, win, cx| {
            if win.is_window_active() && win.window_handle().window_id() == id {
                let controller = &mut app.startup.controller;
                let before = controller.state;
                controller.refresh();
                if before != controller.state {
                    cx.notify();
                }
                #[cfg(target_os = "macos")]
                app.recheck_after_activation(win, cx);
            }
        })
        .detach();
        Self {
            controller,
            window: id,
        }
    }
    pub(crate) fn reset(&mut self, lang: Language) -> anyhow::Result<()> {
        self.controller.reset(lang)
    }
}

fn system_pane() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.LoginItems-Settings.extension")
    } else if cfg!(windows) {
        Some("ms-settings:startupapps")
    } else {
        None
    }
}

impl Resona {
    fn change_startup(&mut self, enable: bool, win: &Window, cx: &mut Context<Self>) {
        if win.window_handle().window_id() != self.startup.window
            || win.root::<Self>().flatten().is_none()
        {
            return;
        }
        if self.profile.using_original() {
            self.error = Some(
                self.lang
                    .t(
                        "Управляйте основной библиотекой в Resona.",
                        "Manage the original library in Resona.",
                    )
                    .into(),
            );
        } else if let Err(error) = self.startup.controller.set(enable, self.lang) {
            self.error = Some(error.to_string());
        }
        cx.notify();
    }

    pub(crate) fn startup_settings(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let mac = cfg!(target_os = "macos");
        let state = self.startup.controller.state;
        let close = if mac {
            l.t(
                "При закрытии окна или нажатии ⌘Q",
                "When closing the window or pressing ⌘Q",
            )
        } else {
            l.t("При закрытии окна", "When closing the window")
        };
        let hint = if mac && self.profile.library.settings()["quitToTray"] == false {
            l.t(
                "После выхода диктовка недоступна.",
                "Dictation is unavailable after you quit Resona.",
            )
        } else if mac {
            l.t(
                "В строке меню диктовка остаётся доступна.",
                "Dictation stays available in the menu bar.",
            )
        } else {
            l.t(
                "В трее диктовка остаётся доступна.",
                "Dictation remains available when hidden in the tray.",
            )
        };
        let launch = l.t(
            "Открывать Resona при входе в систему",
            "Open Resona at login",
        );
        let settings = l.t("Системные настройки", "System settings");
        let row = |id: &'static str,
                   title: &'static str,
                   hint: &'static str,
                   control: Div,
                   last: bool| {
            self.appearance.observe(
                id,
                div()
                    .flex()
                    .when(last, |r| r.items_end())
                    .when(!last, |r| r.items_start())
                    .gap(px(crate::settings::GROUP_GAP))
                    .min_h(px(ACTION_HEIGHT))
                    .flex_none()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(title))
                            .child(
                                div()
                                    .id(id)
                                    .role(Role::Status)
                                    .text_color(p.muted)
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .child(hint),
                            ),
                    )
                    .child(control),
            )
        };
        let duration = l.t("Закрывать уведомления через", "Dismiss notifications after");
        let enabled = state.registered();
        let launch_switch = p
            .switch_face("startup", launch, enabled, state.available())
            .when(state.available(), |el| {
                el.on_click(
                    cx.listener(move |app, _, win, cx| app.change_startup(!enabled, win, cx)),
                )
            });
        let group = self
            .display_group()
            .flex_none()
            .child(row(
                "startup-close",
                close,
                hint,
                self.close_picker(close, cx),
                false,
            ))
            .child(row(
                "startup-notifications",
                duration,
                l.t(
                    "При наведении отсчёт останавливается.",
                    "Hover to pause the countdown.",
                ),
                self.picker(crate::appearance::Picker::NotificationTime, duration, cx),
                false,
            ))
            .child(row(
                "startup-launch",
                launch,
                state.description(l),
                // Align the visible bottom of the track with the card inset.
                // Keep its full-height target for pointer and keyboard focus.
                div()
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .relative()
                    .top(px((ACTION_HEIGHT - crate::settings::SWITCH_HEIGHT) / 2.))
                    .child(launch_switch),
                true,
            ))
            .when_some(
                system_pane().filter(|_| state.needs_settings()),
                |el, url| {
                    el.child(
                        div().flex().justify_end().child(
                            p.secondary_button("startup-system", settings)
                                .h(px(ACTION_HEIGHT))
                                .px(px(12.))
                                .child(settings)
                                .on_click(move |_, _, cx| {
                                    if !cfg!(test) {
                                        cx.open_url(url);
                                    }
                                }),
                        ),
                    )
                },
            );
        self.appearance.observe(
            "startup-section",
            self.settings_section(l.t("Поведение приложения", "App behavior"), None)
                .w_full()
                .child(group),
        )
    }
}
