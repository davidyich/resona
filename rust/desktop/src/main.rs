#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod appearance;
mod archive;
mod calendar;
mod chat;
#[cfg(all(test, any(windows, all(target_os = "macos", feature = "gpu-probe"))))]
mod cli_test;
mod compact;
mod date;
#[cfg(any(test, all(windows, feature = "dock-filter")))]
mod density;
mod detail;
mod dictation;
mod dictionary;
mod dock;
mod editor;
mod erase;
mod find;
mod help;
mod inline;
mod markdown;
mod media;
mod models;
mod motion;
mod navigation;
mod notes;
mod notification;
mod objects;
mod overlay;
mod picker;
mod player;
mod profile;
mod provider;
mod recipes;
mod recordings;
mod scrollbar;
mod settings;
mod setup;
mod speech;
mod startup;
mod storage;
mod style;
mod tasks;
#[cfg(feature = "test-channel")]
mod test_tools;
mod transcript;
mod tray;
mod unlock;
mod updates;
mod vocabulary;
mod windows;
mod workspace;

use gpui::{prelude::*, *};
use notification::Host as _;
use profile::Profile;
use setup::Phase;
use style::{Language, Palette};
use workspace::{Filter, Page};

struct Resona {
    profile: Profile,
    #[cfg(feature = "test-channel")]
    test_tools: test_tools::TestTools,
    focus: FocusHandle,
    lang: Language,
    palette: Palette,
    settings_tab: settings::Tab,
    startup: startup::Startup,
    erase: erase::Erase,
    appearance: appearance::Appearance,
    phase: Phase,
    guide: setup::Guide,
    languages: bool,
    help: help::Help,
    support: help::Support,
    page: Page,
    filter: Filter,
    reader: detail::Reader,
    catalog: recordings::Catalog,
    scrollbar: scrollbar::Scrollbar,
    current: Option<String>,
    tab: detail::Tab,
    recording_note: bool,
    compact: compact::State,
    windows: windows::Windows,
    tray: tray::Tray,
    archive: archive::Archive,
    storage: storage::StoragePanel,
    confirm: Option<actions::Confirm>,
    original: Option<String>,
    updates: updates::Updates,
    media: media::Media,
    asr: Option<(String, std::sync::Arc<speech::Job>)>,
    models: models::Inventory,
    vocabulary: vocabulary::Vocabulary,
    calendar: calendar::Calendar,
    transport: Option<Entity<player::Transport>>,
    inline: Option<inline::Draft>,
    date: Option<date::Picker>,
    chat: chat::Chat,
    provider: Option<provider::ProviderForm>,
    notification: Option<notification::Notice>,
    schedule: recipes::Schedule,
    tasks: tasks::Tasks,
    objects: objects::Objects,
    dictation: dictation::Dictation,
    indicator: Option<Entity<overlay::Signal>>,
    indicator_fallback: bool,
    search: Entity<editor::Editor>,
    dock_focus: FocusHandle,
    find: find::Find,
    history: navigation::History,
    hits: Vec<resona_cli::SearchHit>,
    search_open: bool,
    dock_clearance: Pixels,
    motion: motion::Motion,
    editing: Option<Entity<editor::Editor>>,
    pending_note: Option<notes::Pending>,
    note_links: notes::Catalog,
    drawer: bool,
    collapsed: bool,
    recording_panel: Option<workspace::PanelRestore>,
    error: Option<String>,
}

impl Resona {
    fn new(profile: Profile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        style::init_fonts(cx);
        #[cfg(all(windows, feature = "dock-filter"))]
        density::restore(profile.path(), window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |win, cx| {
            this.update(cx, |app, cx| app.request_close(win, cx))
                .unwrap_or(true)
        });
        let search = cx.new(|cx| {
            editor::Editor::new(
                String::new(),
                profile
                    .lang
                    .t("Найти в библиотеке…", "Find in library…")
                    .into(),
                false,
                cx,
            )
            .search()
        });
        cx.subscribe_in(&search, window, Self::on_search).detach();
        let dock_focus = cx.focus_handle().tab_stop(false);
        cx.on_focus_out(&dock_focus, window, |app, _, _, cx| {
            // A recipe editor opened from the dock returns focus to its trigger.
            if app.search_open
                && !app.schedule.open()
                && !app.chat_sources_open()
                && !app.objects.graph_options_open()
            {
                app.search_open = false;
                cx.notify();
            }
        })
        .detach();
        let vocabulary = vocabulary::Vocabulary::new(profile.lang, window, cx);
        let chat = chat::Chat::new(profile.lang, cx);
        let mut app = Self {
            focus,
            lang: profile.lang,
            phase: profile.phase,
            guide: setup::Guide::load(&profile),
            palette: appearance::palette(&profile, window.appearance()),
            appearance: appearance::Appearance::default(),
            settings_tab: settings::Tab::System,
            startup: startup::Startup::new(&profile, window, cx),
            erase: erase::Erase::new(window),
            tasks: tasks::Tasks::load(profile.path()).with_spaces(profile.library.settings()),
            objects: objects::Objects::default(),
            dictation: dictation::Dictation::default(),
            #[cfg(feature = "test-channel")]
            test_tools: test_tools::TestTools::new(&profile, window, cx),
            archive: archive::Archive::new(&profile, cx),
            storage: storage::StoragePanel::new(cx),
            profile,
            languages: false,
            help: help::Help::Closed,
            support: help::Support::new(cx),
            indicator: None,
            indicator_fallback: false,
            page: Page::Library,
            filter: Filter::All,
            reader: detail::Reader::default(),
            catalog: recordings::Catalog::default(),
            scrollbar: scrollbar::Scrollbar::default(),
            current: None,
            confirm: None,
            original: None,
            updates: updates::Updates::default(),
            drawer: false,
            collapsed: false,
            recording_panel: None,
            error: None,
            tab: detail::Tab::Transcript,
            recording_note: false,
            compact: compact::State::default(),
            windows: windows::Windows::new(window),
            tray: tray::Tray::default(),
            media: media::Media::default(),
            asr: None,
            models: models::Inventory::default(),
            vocabulary,
            calendar: calendar::Calendar::default(),
            transport: None,
            inline: None,
            date: None,
            pending_note: None,
            note_links: Default::default(),
            chat,
            provider: None,
            notification: None,
            schedule: recipes::Schedule::default(),
            search,
            dock_focus,
            find: find::Find::default(),
            history: navigation::History::default(),
            hits: Vec::new(),
            search_open: false,
            dock_clearance: px(dock::CLOSED_HEIGHT),
            motion: motion::Motion::default(),
            editing: None,
        };
        if app.profile.import_move_pending {
            app.error = Some(app.lang.t(
                "Не удалось скопировать библиотеку в «Документы». Открыта прежняя папка. Проверьте доступ и свободное место, затем перезапустите Resona.",
                "Couldn’t copy the library to Documents. Your previous folder is still open. Check permissions and free space, then restart Resona.",
            ).into());
        }
        app.resume_setup(cx);
        if app.phase == Phase::Library {
            // A recovered library can replace the loading view while the
            // window is occluded. Don't wait for the next draw to serve it.
            app.refresh_library_cli();
            app.refresh_models();
        }
        if app.phase == Phase::Library && app.profile.consume_whats_new() {
            app.show_support(help::Help::WhatsNew, window, cx);
        }
        app.restore_updates(cx);
        app.observe_indicator(cx);
        app.init_dictation(window, cx);
        cx.observe_self(|app, _| {
            if app.phase == Phase::Library {
                app.motion
                    .navigation_changed(app.page, app.current.as_deref());
            }
        })
        .detach();
        if !cfg!(test) {
            let (changed, events) = async_channel::bounded(1);
            let watch = resona_platform::preferences::watch(move || {
                let _ = changed.try_send(());
            });
            cx.observe_window_activation(window, move |_, window, _| {
                if window.is_window_active() {
                    watch.refresh();
                }
            })
            .detach();
            cx.spawn(async move |_, cx| {
                while events.recv().await.is_ok() {
                    cx.update(|cx| cx.refresh_windows());
                }
            })
            .detach();
        }
        Self::observe_audio_power(cx);
        app.start_tray(window, cx);
        Self::start_schedule(cx);
        Self::start_archive(cx);
        app
    }

    fn refresh_library_cli(&mut self) {
        if self.phase == Phase::Library
            && !self.erase.busy()
            && let Err(error) = self.profile.refresh_cli()
        {
            self.error = Some(error.to_string());
        }
    }

    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.erase.busy() {
            return false;
        }
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return false;
        }
        if self.storage.busy() {
            self.error = Some(
                self.lang
                    .t(
                        "Дождитесь сохранения библиотеки.",
                        "Wait for the library to finish saving.",
                    )
                    .into(),
            );
            cx.notify();
            return false;
        }
        if self.archive.busy() {
            self.error = Some(
                self.lang
                    .t(
                        "Дождитесь окончания синхронизации.",
                        "Wait for sync to finish.",
                    )
                    .into(),
            );
            cx.notify();
            return false;
        }
        if self.busy() || self.asr.is_some() {
            self.stop_audio();
            self.cancel_asr();
            self.error = Some(
                self.lang
                    .t(
                        "Сохраняем звук. Закройте окно после сохранения.",
                        "Saving audio. Close the window after saving.",
                    )
                    .into(),
            );
            cx.notify();
            return false;
        }
        if self.analysis_busy() {
            self.cancel_all_analyses();
        }
        true
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.dismiss_notice() {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.erase.busy() || self.storage.open() {
            // AppKit inserts printable text only after an unhandled key-down.
            // Skip library shortcuts while the dialog owns focus, but let its
            // password editor keep the native text input path.
            if self.erase.busy()
                || self.storage.busy()
                || !self.storage.editing_password(window, cx)
            {
                cx.stop_propagation();
            }
            return;
        }
        if self.dictation_key(event, window, cx) {
            return;
        }
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" if self.close_erase(window, cx) => (),
            "escape" if self.dismiss_date(window, cx) => (),
            "escape" if self.close_row_menu(window, cx) => (),
            "escape" if self.close_confirm(window, cx) => (),
            "escape" if self.close_import_dialog(window, cx) => (),
            "escape" if self.escape_appearance(cx) => (),
            #[cfg(feature = "test-channel")]
            "escape" if self.close_test_dialog(window, cx) => (),
            "escape" if self.dismiss_audio_layer(window, cx) => (),
            "escape" if self.close_help(window, cx) => (),
            "escape" if self.escape_setup(cx) => (),
            "escape" if self.schedule.dismiss() => (),
            "escape" if self.close_calendar_overlay(window, cx) => (),
            "escape" if self.close_tasks_overlay(window, cx) => (),
            "escape" if self.close_objects_overlay(window, cx) => (),
            "escape" if self.vocabulary.edit.is_some() => self.close_word(window, cx),
            "k" if (key.modifiers.control || key.modifiers.platform)
                && self.phase == Phase::Library
                && self.confirm.is_none()
                && self.date.is_none()
                && !self.erase.open()
                && matches!(self.help, help::Help::Closed)
                && self.vocabulary.edit.is_none()
                && !self.calendar.has_editor()
                && !self.tasks.has_editor()
                && !self.objects.has_editor()
                && !self.schedule.open() =>
            {
                self.open_search(window, cx)
            }
            "escape" if self.search_open => self.search_open = false,
            "home" | "end" | "pageup" | "pagedown"
                if self.focus.is_focused(window)
                    && self.phase == Phase::Library
                    && !self.drawer
                    && !self.search_open
                    && self.scrollbar.jump(&key.key) => {}
            "tab" if key.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" if self.error.is_some() => self.error = None,
            "escape" if self.languages => self.languages = false,
            "escape" if self.drawer => self.drawer = false,
            "escape" if self.current.is_some() => self.navigate(false, window, cx),
            "escape" if self.page == Page::Settings => self.page = Page::Library,
            _ => return,
        }
        cx.stop_propagation();
        if self.current.is_none() {
            self.editing = None;
        }
        cx.notify();
    }
}

impl Render for Resona {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.palette = appearance::palette(&self.profile, win.appearance());
        self.library_material(win);
        if self.editing.is_none() {
            self.flush_note(cx);
        }
        if !self.erase.busy() {
            self.refresh_dictation(cx);
            self.refresh_transport(cx);
        }
        self.refresh_library_cli();
        let palette = self.palette;
        let size = win.viewport_size();
        self.storage.prepare(&self.focus, win, cx);
        let body = if size.width <= px(0.) || size.height <= px(0.) {
            // Windows can provide a zero-sized client before the first resize.
            // A list must never try to lay out all records in that interim frame.
            div()
        } else {
            self.profile.size = size;
            match self.phase {
                Phase::Library => {
                    if !self.erase.busy() {
                        self.observe_navigation(cx);
                        self.reset_row_menu();
                        self.refresh_find(cx);
                        self.refresh_provider(cx);
                        self.refresh_review(cx);
                        self.refresh_chat(cx);
                        self.prepare_blank_note(cx);
                    }
                    self.motion
                        .frame(self.page, self.current.as_deref(), self.search_open, win);
                    self.workspace(size, win, cx)
                }
                _ => self.setup(size, cx),
            }
        };
        #[cfg(feature = "test-channel")]
        let body = body.children(self.test_dialog(cx));
        let root = Self::navigation_root(cx)
            .id("resona")
            .track_focus(&self.focus);
        #[cfg(target_os = "macos")]
        let root = root.when(self.capturing_shortcut(), |el| {
            el.key_context("ResonaShortcutCapture")
        });
        #[cfg(all(windows, feature = "dock-filter"))]
        let root = root.capture_key_down(cx.listener(|app, event, win, cx| {
            if !app.capturing_shortcut() {
                density::handle(app.profile.path(), event, win, cx, app.lang, &mut app.error);
            }
        }));
        root.on_key_down(cx.listener(Self::key))
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(crate::style::FONT)
            .text_size(px(14.))
            .line_height(px(22.))
            .text_color(palette.ink)
            .bg(self.library_tint())
            .child(body)
            .children(self.row_menu(cx))
            .children(self.date_popup(cx))
            .children(self.calendar_overlay(cx))
            .children(self.audio_sources(cx))
            .children(self.tasks_overlay(cx))
            .children(self.objects_overlay(cx))
            .children(self.recipe_modal(size, cx))
            .children(self.help_modal(size, cx))
            .children(self.archive_guide_overlay(size, cx))
            .children(self.storage_overlay(size, cx))
            .children(self.import_errors(cx))
            .children(self.confirm_dialog(cx))
            .when(self.indicator_fallback, |el| {
                el.children(self.dictation_overlay(win, cx))
            })
            .when_some(self.vocabulary.edit.as_ref(), |el, form| {
                el.child(self.word_dialog(form, cx))
            })
            .children(self.erase_dialog(cx))
            .child(picker::Panel::exits())
            .children(self.notice_overlay(
                palette,
                self.lang,
                size.width,
                self.notice_seconds(),
                cx,
            ))
    }
}

#[cfg(all(windows, feature = "test-channel"))]
fn windows_test_app_id(exe: &std::path::Path) -> String {
    let release = exe
        .parent()
        .and_then(|dir| std::fs::read(dir.join("build.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|receipt| {
            receipt["configuration"] == "release"
                && receipt["channel"] == "Test"
                && receipt["version"] == profile::VERSION
        });
    // Both the portable zip and the installer contain the stage receipt.
    // A development binary must not populate Explorer's release icon cache.
    if release {
        profile::APP_ID.to_owned()
    } else {
        "run.devos.resona.test.gpui.dev".to_owned()
    }
}

#[cfg(all(windows, feature = "test-channel"))]
fn setup_test_link() -> anyhow::Result<()> {
    use anyhow::ensure;
    let exe = std::env::current_exe()?;
    let key = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Resona Test GPUI")?;
    let dir = std::path::PathBuf::from(key.get_string("InstallLocation")?);
    ensure!(
        std::env::args_os().count() == 2
            && exe == dir.join("resona.exe")
            && key.get_string("DisplayVersion")? == profile::VERSION
            && std::fs::read(dir.join(".gpui-Test"))? == profile::VERSION.as_bytes()
            && windows_test_app_id(&exe) == profile::APP_ID,
        "Expected a registered Resona Test installation"
    );
    // NSIS has just created this shortcut. Only stamp our own entry, never
    // create a Start menu entry when running the portable build or a probe.
    let shell = resona_platform::shell_link::Shell::new()?;
    let link = shell.programs()?.join("Resona Test (GPUI).lnk");
    ensure!(shell.target(&link)?.as_ref() == Some(&exe));
    shell.save(&link, &exe, profile::APP_ID)?;
    Ok(())
}

fn main() -> anyhow::Result<()> {
    #[cfg(all(windows, feature = "test-channel"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--setup-links")) {
        return setup_test_link();
    }
    #[cfg(all(windows, feature = "installed", not(feature = "test-channel")))]
    if let Some(result) = updates::stable::installer_action() {
        return result;
    }
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        not(test),
        feature = "gpu-probe",
        feature = "test-channel",
        not(feature = "installed")
    ))]
    if std::env::args().nth(1).as_deref() == Some("--probe-native-overlays") {
        return overlay::mac_probe::run();
    }
    #[cfg(all(
        debug_assertions,
        not(test),
        feature = "gpu-probe",
        feature = "dock-filter",
        feature = "test-channel",
        not(feature = "installed")
    ))]
    if std::env::args().nth(1).as_deref() == Some("--probe-control-themes") {
        return appearance::theme_probe::run();
    }
    #[cfg(all(
        target_os = "macos",
        any(feature = "installed", feature = "test-channel"),
        not(test)
    ))]
    if let Some(result) = updates::mac::worker() {
        return result;
    }
    if let Some(result) = resona_audio::speech::activity_worker() {
        return result.map_err(Into::into);
    }
    if let Some(result) = speech::dictation_worker() {
        return result;
    }
    if let Some(result) = speech::openai_worker() {
        return result;
    }
    let mut request = profile::Launch::parse(std::env::args().skip(1))?;
    let parent_exited = erase::wait_for_relaunch_parent();
    let first = unlock::initial_frame(&mut request, cfg!(windows) && parent_exited);
    #[cfg(target_os = "macos")]
    if first.is_err() && request.reopen_owner() {
        return Ok(());
    }
    let app = gpui_platform::application();
    let launch = unlock::prepare(request, first, app.background_executor());
    #[cfg(all(windows, feature = "test-channel"))]
    let (app_id, _taskbar) = {
        let exe = std::env::current_exe()?;
        let id = windows_test_app_id(&exe);
        let hook = resona_platform::Surface::bind_taskbar(
            &exe,
            &id,
            profile::PRODUCT,
            include_bytes!("../art/tray-test.png"),
            include_bytes!("../art/active.png"),
        )
        .map_err(|error| eprintln!("Windows taskbar: {error}"))
        .ok();
        (id, hook)
    };
    #[cfg(not(all(windows, feature = "test-channel")))]
    let app_id = profile::APP_ID;
    #[cfg(all(windows, feature = "installed", not(feature = "test-channel")))]
    let _taskbar = if updates::stable::registered().unwrap_or(false) {
        resona_platform::Surface::bind_taskbar(
            &std::env::current_exe()?,
            app_id,
            profile::PRODUCT,
            include_bytes!("../art/tray.png"),
            include_bytes!("../art/active.png"),
        )
        .ok()
    } else {
        None
    };
    app.run(move |cx| {
        cx.set_app_identity(app_id.as_ref(), profile::PRODUCT);
        style::init_fonts(cx);
        editor::init(cx);
        // AppKit's terminate: exits the process without returning from run().
        // GPUI polls the shutdown future after dropping the windows, including
        // their profile and library leases. Do not spawn in the callback itself.
        #[cfg(target_os = "macos")]
        cx.on_app_quit(|_| async {
            if let Err(error) = erase::relaunch_if_requested() {
                eprintln!("Could not restart Resona: {error}");
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        launch(cx);
        cx.activate(true);
    });
    #[cfg(windows)]
    resona_platform::shutdown_materials();
    #[cfg(not(target_os = "macos"))]
    erase::relaunch_if_requested()?;
    Ok(())
}
