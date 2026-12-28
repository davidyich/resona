use crate::{Phase, Resona, help::Help, profile::PRODUCT, style::Language};
use gpui::{Context, Window, WindowAppearance};
use std::sync::Arc;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

#[cfg(target_os = "macos")]
pub(crate) mod mac {
    use super::{Language, PRODUCT, Resona};
    use gpui::{AnyWindowHandle, App, KeyBinding, Menu, MenuItem, NoAction, actions};

    actions!(resona, [CloseApplication, QuitApplication]);

    pub fn bind(window: AnyWindowHandle, cx: &mut App) {
        // A window without a focused editor may have no GPUI key context.
        // Bind globally, then let shortcut assignment handle the raw key.
        let capture = Some("ResonaShortcutCapture");
        cx.bind_keys([
            KeyBinding::new("cmd-q", CloseApplication, None),
            KeyBinding::new("cmd-й", CloseApplication, None),
            KeyBinding::new("cmd-q", NoAction {}, capture),
            KeyBinding::new("cmd-й", NoAction {}, capture),
        ]);
        cx.on_action(move |_: &CloseApplication, cx| close(window, false, cx));
        cx.on_action(move |_: &QuitApplication, cx| close(window, true, cx));
    }

    fn close(window: AnyWindowHandle, explicit_quit: bool, cx: &mut App) {
        // The key window may be the recorder. Resolve the main window's current
        // root after key dispatch, including when Unlock was replaced in place.
        cx.defer(move |cx| {
            let _ = window.update(cx, |root, win, cx| {
                if let Ok(owner) = root.downcast::<Resona>() {
                    owner.update(cx, |app, cx| {
                        if !explicit_quit && app.capturing_shortcut() {
                            return;
                        }
                        if !explicit_quit && app.close_to_tray() {
                            app.request_close(win, cx);
                        } else {
                            app.request_quit(win, cx);
                        }
                    });
                } else {
                    win.remove_window();
                }
            });
        });
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum CommandQ {
        Quit,
        Hide,
        Capture,
    }

    pub fn state(app: &Resona) -> (Language, CommandQ) {
        let command = if app.capturing_shortcut() {
            CommandQ::Capture
        } else if app.close_to_tray() {
            CommandQ::Hide
        } else {
            CommandQ::Quit
        };
        (app.lang, command)
    }

    pub fn menu((lang, command): (Language, CommandQ), cx: &App) {
        let quit = lang.t("Выйти из Resona", "Quit Resona");
        let items = match command {
            CommandQ::Hide => vec![
                MenuItem::action(
                    lang.t("Свернуть в строку меню", "Hide in Menu Bar"),
                    CloseApplication,
                ),
                MenuItem::action(quit, QuitApplication),
            ],
            CommandQ::Quit => vec![MenuItem::action(quit, CloseApplication)],
            // AppKit still matches native menu shortcuts when GPUI defers to raw input.
            CommandQ::Capture => vec![MenuItem::action(quit, QuitApplication)],
        };
        cx.set_menus([Menu::new(PRODUCT).items(items)]);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Status {
    setup: bool,
    language: Language,
    dark: bool,
    paused: Option<bool>,
    meetings: bool,
    notes: bool,
}

fn image(recording: bool, _dark: bool) -> anyhow::Result<Icon> {
    #[cfg(feature = "test-channel")]
    let bytes: &[u8] = if recording {
        include_bytes!("../art/tray-test-recording.png")
    } else {
        include_bytes!("../art/tray-test.png")
    };
    #[cfg(not(feature = "test-channel"))]
    let bytes: &[u8] = if recording {
        include_bytes!("../art/active.png")
    } else if cfg!(target_os = "macos") {
        include_bytes!("../art/tray.png")
    } else if _dark {
        include_bytes!("../art/tray-win-dark.png")
    } else {
        include_bytes!("../art/tray-win-light.png")
    };
    let side = if cfg!(windows) { 24 } else { 18 };
    let rgba = image::load_from_memory(bytes)?
        .resize_exact(side, side, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    Ok(Icon::from_rgba(rgba.into_raw(), side, side)?)
}

impl Status {
    fn menu(self) -> anyhow::Result<Menu> {
        let l = self.language;
        let menu = Menu::new();
        let add = |id: &str, caption: &str, enabled: bool| {
            menu.append(&MenuItem::with_id(id, caption, enabled, None))
        };
        if let Some(paused) = self.paused {
            add(
                "pause",
                if paused {
                    l.t("Продолжить запись", "Resume recording")
                } else {
                    l.t("Пауза", "Pause")
                },
                true,
            )?;
            add("stop", l.t("Завершить запись", "Stop recording"), true)?;
        } else {
            if self.meetings {
                add(
                    "meeting",
                    l.t("Записать встречу", "Record meeting"),
                    self.setup,
                )?;
            }
            if self.notes {
                add(
                    "note",
                    l.t("Голосовая заметка", "Record voice note"),
                    self.setup,
                )?;
            }
        }
        if self.meetings || self.notes {
            add("import", l.t("Импорт аудио…", "Import audio…"), self.setup)?;
        }
        add("library", l.t("Открыть библиотеку", "Open library"), true)?;
        if self.meetings || self.notes || self.paused.is_some() {
            add("mini", l.t("Компактная панель", "Compact bar"), self.setup)?;
        }
        add(
            "folder",
            l.t("Открыть папку записей", "Open recordings folder"),
            true,
        )?;
        add("help", l.t("Помощь по Resona", "Resona help"), self.setup)?;
        add(
            "updates",
            l.t("Проверить обновления…", "Check for updates…"),
            self.setup,
        )?;
        add("hide", l.t("Скрыть все окна", "Hide all windows"), true)?;
        add("quit", l.t("Выйти из Resona", "Quit Resona"), true)?;
        Ok(menu)
    }
}

#[derive(Default)]
pub struct Tray {
    icon: Option<TrayIcon>,
    status: Option<Status>,
}
impl Tray {
    pub fn installed(&self) -> bool {
        self.icon.is_some()
    }
    fn apply(&mut self, status: Status) -> anyhow::Result<()> {
        if self.status == Some(status) {
            return Ok(());
        }
        self.status = Some(status);
        let recording = status.paused.is_some();
        #[cfg(target_os = "macos")]
        let template = !cfg!(feature = "test-channel") && !recording;
        let icon = image(recording, status.dark)?;
        let label = match status.paused {
            Some(true) => status.language.t(" · Пауза", " · Paused"),
            Some(false) => status.language.t(" · Идёт запись", " · Recording"),
            None => "",
        };
        let tooltip = format!("{PRODUCT}{label}");
        let menu = Box::new(status.menu()?);
        if let Some(tray) = &self.icon {
            #[cfg(target_os = "macos")]
            if template {
                tray.set_icon_templated(Some(icon))?;
            } else {
                tray.set_icon(Some(icon))?;
            }
            #[cfg(windows)]
            tray.set_icon(Some(icon))?;
            tray.set_tooltip(Some(tooltip))?;
            tray.set_menu(Some(menu));
        } else {
            let builder = TrayIconBuilder::new().with_id(PRODUCT);
            #[cfg(target_os = "macos")]
            let builder = if template {
                builder.with_icon_templated(icon)
            } else {
                builder.with_icon(icon)
            };
            #[cfg(windows)]
            let builder = builder.with_icon(icon);
            self.icon = Some(
                builder
                    .with_tooltip(tooltip)
                    .with_menu_on_left_click(false)
                    .with_menu_on_right_click(true)
                    .with_menu(menu)
                    .build()?,
            );
        }
        Ok(())
    }
}

impl Resona {
    pub fn start_tray(&mut self, win: &Window, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let (sender, receiver) = async_channel::unbounded::<String>();
        let menus = sender.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = menus.try_send(event.id.0);
        })));
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = sender.try_send("toggle".into());
            }
        }));
        cx.spawn_in(win, async move |this, cx| {
            while let Ok(command) = receiver.recv().await {
                if cx
                    .update(|win, cx| {
                        this.update(cx, |app, cx| app.tray_command(&command, win, cx))
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.update_tray(win.appearance());
        #[cfg(target_os = "macos")]
        let mut menu = mac::state(self);
        #[cfg(target_os = "macos")]
        mac::menu(menu, cx);
        cx.observe_self(move |app, cx| {
            app.update_tray(cx.window_appearance());
            #[cfg(target_os = "macos")]
            if menu != mac::state(app) {
                menu = mac::state(app);
                mac::menu(menu, cx);
            }
        })
        .detach();
    }

    pub fn update_tray(&mut self, appearance: WindowAppearance) {
        if cfg!(test) {
            return;
        }
        let prefs = self.profile.library.settings();
        let status = Status {
            setup: self.phase == Phase::Library,
            language: self.lang,
            dark: matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            paused: self.recording_state(),
            meetings: prefs["meetingsEnabled"] != false,
            notes: prefs["voiceNotesEnabled"] != false,
        };
        #[cfg(all(windows, feature = "test-channel"))]
        resona_platform::Surface::set_taskbar_recording(
            status
                .paused
                .map(|_| status.language.t("Идёт запись", "Recording")),
        );
        if let Err(error) = self.tray.apply(status) {
            self.error = Some(error.to_string());
        }
    }
    fn tray_command(&mut self, command: &str, win: &mut Window, cx: &mut Context<Self>) {
        if self.erase.busy() {
            return;
        }
        let ready = self.phase == Phase::Library;
        match command {
            "toggle" if self.windows.mini_visible() || resona_platform::visible(win) => {
                self.hide_windows(win, cx)
            }
            "toggle" if self.windows.prefer_mini => self.open_mini(false, win, cx),
            "library" | "toggle" => self.show_library(win, cx),
            "hide" => self.hide_windows(win, cx),
            "quit" => self.request_quit(win, cx),
            "mini" if ready => self.open_mini(false, win, cx),
            "meeting" | "note" if ready => {
                self.tray_record(command == "note", cx);
                if !resona_platform::visible(win) {
                    self.open_mini(false, win, cx);
                }
            }
            "pause" => self.tray_pause(),
            "stop" => self.tray_stop(),
            "import" if ready => {
                self.show_library(win, cx);
                self.tray_import(cx);
            }
            "help" if ready => {
                self.show_library(win, cx);
                self.show_support(Help::Topics(None), win, cx);
            }
            "updates" if ready => {
                self.show_library(win, cx);
                self.show_support(Help::Updates, win, cx);
                self.check_updates(win, cx);
            }
            "folder" => {
                if let Ok(url) = url::Url::from_directory_path(self.profile.library.root()) {
                    cx.open_url(url.as_str());
                }
            }
            _ => return,
        }
        cx.notify();
    }
}
