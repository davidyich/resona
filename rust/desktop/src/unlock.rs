use crate::{
    Language, Palette, Profile, Resona,
    appearance::{Appearance, Picker, PickerHost},
    editor::{Editor, EditorEvent},
    notification::{Host as _, Notice},
    profile::{FirstFrame, Launch, PRODUCT},
    settings::ACTION_HEIGHT,
    setup::{Goal, WelcomeHost},
    style::drag,
};
use gpui::{prelude::*, *};
#[cfg(all(
    test,
    target_os = "macos",
    feature = "test-channel",
    feature = "gpu-probe"
))]
mod mac_render_test;
#[cfg(all(test, windows))]
mod render_test;

#[::core::prelude::v1::test]
#[cfg(windows)]
fn missing_key_requires_valid_recovery_password() -> anyhow::Result<()> {
    use anyhow::ensure;
    use resona_library::{Entry, WindowsKeychain};
    let temp = tempfile::tempdir()?;
    let request = Launch::parse([format!("--user-data-dir={}", temp.path().display())])?;
    let mut profile = Profile::open(request.clone(), None)?;
    let lib = &mut profile.library;
    let mut saved = Entry::new("note", "Recovery fixture");
    saved.status = "ready".to_owned();
    let id = saved.id.clone();
    lib.put(saved)?;
    lib.enable_encryption(&WindowsKeychain::for_profile(temp.path())?, None)?;
    let password = lib.library_password()?;
    let key = lib.root().join("master.key");
    drop(profile);
    std::fs::rename(&key, temp.path().join("unavailable.key"))?;
    for pass in [None, Some("wrong")] {
        let err = Profile::open(request.clone(), pass)
            .err()
            .ok_or_else(|| anyhow::anyhow!("opened without a valid password"))?;
        ensure!(locked(&err), "unexpected error {err}");
        ensure!(!key.exists());
    }
    let mut recovered = Profile::open(request.clone(), Some(&password))?;
    ensure!(recovered.library.recovered() && recovered.library.is_writable());
    recovered
        .library
        .update(&id, serde_json::json!({"title":"After recovery"}))?;
    ensure!(Profile::open(request.clone(), Some(&password)).is_err());
    drop(recovered);
    ensure!(!key.exists());
    let reopened = Profile::open(request, Some(&password))?;
    ensure!(
        reopened
            .library
            .get(&id)
            .is_some_and(|e| e.title == "After recovery")
    );
    Ok(())
}

fn options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        inactive_frame_interval: crate::motion::INACTIVE_FRAME_INTERVAL,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(560.), px(410.))),
        titlebar: Some(TitlebarOptions {
            title: Some(PRODUCT.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(20.))),
        }),
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

fn open(
    profile: Profile,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Resona>>> {
    cx.open_window(options(bounds), move |win, cx| {
        #[cfg(target_os = "macos")]
        crate::tray::mac::bind(win.window_handle(), cx);
        #[cfg(all(
            target_os = "macos",
            any(feature = "installed", feature = "test-channel"),
            not(test)
        ))]
        crate::updates::mac::confirm_launch(win);
        cx.new(|cx| Resona::new(profile, win, cx))
    })
}

fn locked(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<resona_library::Error>(),
        Some(resona_library::Error::Locked | resona_library::Error::Authentication)
    )
}

#[cfg(target_os = "macos")]
fn watch_reopens(request: &Launch, cx: &mut App) {
    let Some(reopens) = request.reopen_requests() else {
        return;
    };
    cx.spawn(async move |cx| {
        while reopens.recv().await.is_ok() {
            cx.update(|cx| {
                for handle in cx.windows() {
                    if handle
                        .update(cx, |root, win, cx| {
                            if let Ok(owner) = root.clone().downcast::<Resona>() {
                                owner.update(cx, |app, cx| app.show_library(win, cx));
                            } else if root.downcast::<Unlock>().is_ok() {
                                let _ = resona_platform::present(win, true);
                                win.activate_window();
                                cx.activate(true);
                            } else {
                                return false;
                            }
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            });
        }
    })
    .detach();
}

fn profile_busy(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<std::fs::TryLockError>(),
        Some(std::fs::TryLockError::WouldBlock)
    ) || (cfg!(windows)
        && error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.raw_os_error() == Some(32)))
}

// On Windows the old PID can report exit before its pending file I/O has
// released native.lock. Retry the normal exclusive claim, never remove it.
pub(crate) fn initial_frame(
    request: &mut Launch,
    wait_for_release: bool,
) -> anyhow::Result<FirstFrame> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let result = request.first_frame();
        if !wait_for_release
            || !result.as_ref().is_err_and(profile_busy)
            || Instant::now() >= deadline
        {
            return result;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn relaunch_waits_for_the_previous_profile_lock() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let arg = format!("--user-data-dir={}", temp.path().display());
    let mut request = Launch::parse([arg.clone()])?;
    let lock = std::fs::File::create(temp.path().join("native.lock"))?;
    lock.try_lock()?;
    assert!(
        initial_frame(&mut request, false)
            .as_ref()
            .is_err_and(profile_busy)
    );
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        drop(lock);
    });
    let result = initial_frame(&mut request, true);
    release.join().unwrap();
    assert_eq!(result?, FirstFrame::Welcome);
    assert!(Launch::parse([arg])?.first_frame().is_err());
    assert!(!temp.path().join("vault").exists());
    Ok(())
}

// The profile lease and first-frame decision precede all library access.
// Only an existing plain library can load while the renderer starts. Welcome,
// preview and protected profiles still wait for the UI before any keychain call.
pub fn prepare(
    request: Launch,
    first: anyhow::Result<FirstFrame>,
    executor: BackgroundExecutor,
) -> impl FnOnce(&mut App) {
    let loading = matches!(first, Ok(FirstFrame::Library)).then(|| {
        let request = request.clone();
        executor.spawn(async move { Profile::open(request, None) })
    });
    move |cx| launch(request, first, loading, cx)
}

fn launch(
    request: Launch,
    mut first: anyhow::Result<FirstFrame>,
    mut loading: Option<Task<anyhow::Result<Profile>>>,
    cx: &mut App,
) {
    #[cfg(target_os = "macos")]
    watch_reopens(&request, cx);
    let bounds = Bounds::centered(None, request.bounds, cx);
    // A ready library goes straight to the list. If the disk is slow,
    // the same task continues in a responsive window, without a second open.
    if let Some(task) = &mut loading
        && let std::task::Poll::Ready(result) = std::pin::Pin::new(task)
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        match result {
            Ok(profile) => return open(profile, bounds, cx).detach_and_log_err(cx),
            Err(error) => first = Err(error),
        }
        loading = None;
    }
    cx.open_window(options(bounds), move |win, cx| {
        #[cfg(target_os = "macos")]
        {
            crate::tray::mac::bind(win.window_handle(), cx);
            crate::tray::mac::menu((request.language(), crate::tray::mac::CommandQ::Quit), cx);
        }
        #[cfg(all(
            target_os = "macos",
            any(feature = "installed", feature = "test-channel"),
            not(test)
        ))]
        if first.is_ok() {
            crate::updates::mac::confirm_launch(win);
        }
        cx.new(|cx| {
            let mut view = Unlock::new(request, first, win, cx);
            if let Some(task) = loading {
                view.await_open(task, false, win, cx);
            }
            view
        })
    })
    .detach_and_log_err(cx)
}

struct Unlock {
    profile_busy: bool,
    request: Launch,
    previous_library: Option<std::path::PathBuf>,
    palette: Palette,
    appearance: Appearance,
    languages: bool,
    welcome: bool,
    offer_import: bool,
    opening: bool,
    #[cfg(windows)]
    progress: OpeningProgress,
    choice: Option<Choice>,
    #[cfg(feature = "test-channel")]
    original: bool,
    #[cfg(feature = "test-channel")]
    window: WindowId,
    lang: Language,
    focus: FocusHandle,
    password_button: FocusHandle,
    password: Option<Entity<Editor>>,
    busy: bool,
    recover: bool,
    error: Option<String>,
    notification: Option<Notice>,
}

#[cfg(windows)]
#[derive(Default)]
struct OpeningProgress {
    copying: Option<(usize, usize)>,
    slow: bool,
    _watch: Option<Task<()>>,
}

impl crate::notification::Host for Unlock {
    fn feedback(&mut self) -> (&mut Option<String>, &mut Option<Notice>) {
        (&mut self.error, &mut self.notification)
    }
}

#[derive(Clone, Copy)]
struct Choice {
    import: bool,
    goal: Option<Goal>,
    lang: Language,
}

impl PickerHost for Unlock {
    fn picker_language(&self) -> Language {
        self.lang
    }
    fn picker_prefs(&self) -> &serde_json::Value {
        &serde_json::Value::Null
    }
    fn picker_state(&self) -> &Appearance {
        &self.appearance
    }
    fn picker_state_mut(&mut self) -> &mut Appearance {
        &mut self.appearance
    }
    fn language_list(&self) -> bool {
        self.languages
    }
    fn set_language_list(&mut self, open: bool) {
        self.languages = open;
    }
    fn commit_choice(&mut self, menu: Picker, value: &'static str, cx: &mut Context<Self>) {
        if menu == Picker::Setup && !self.busy {
            let Some(lang) = Language::from_code(value) else {
                return;
            };
            self.lang = lang;
            #[cfg(target_os = "macos")]
            crate::tray::mac::menu((self.lang, crate::tray::mac::CommandQ::Quit), cx);
            if let Some(choice) = &mut self.choice {
                choice.lang = self.lang;
            }
            if let Some(field) = &self.password {
                let name = self.lang.t("Пароль Resona", "Resona password");
                field.update(cx, |editor, cx| editor.relabel(name, name, cx));
                self.error = None;
            }
            cx.notify();
        }
    }
}

impl WelcomeHost for Unlock {
    fn offer_import(&self) -> bool {
        self.offer_import
    }
    fn select_import(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.welcome || self.busy || !self.offer_import {
            return;
        }
        self.languages = false;
        self.choice = Some(Choice {
            import: true,
            goal: None,
            lang: self.lang,
        });
        self.welcome = false;
        self.open_after_choice(win, cx);
    }
    fn setup_palette(&self) -> Palette {
        self.palette
    }
    fn setup_buttons(&self, _: &Context<Self>) -> Div {
        self.palette
            .frame_buttons(self.lang, false, |_, win, _| win.remove_window())
    }
    fn select_goal(&mut self, goal: Option<Goal>, win: &mut Window, cx: &mut Context<Self>) {
        if !self.welcome || self.busy {
            return;
        }
        self.languages = false;
        self.choice = Some(Choice {
            import: false,
            goal,
            lang: self.lang,
        });
        self.welcome = false;
        self.open_after_choice(win, cx);
    }
    #[cfg(feature = "test-channel")]
    fn select_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.welcome
            || self.busy
            || !win.is_window_active()
            || self.window != win.window_handle().window_id()
            || win.root::<Self>().flatten().is_none()
        {
            return;
        }
        if self.request.select_original().is_err() {
            self.error = Some(self.lang.t(
                "Библиотека Resona недоступна. Откройте обычную Resona на этом компьютере и проверьте папку библиотеки.",
                "The Resona library is unavailable. Open the regular Resona app on this computer and check the library folder."
            ).to_owned());
            cx.notify();
            return;
        }
        self.original = true;
        self.welcome = false;
        self.languages = false;
        self.open_after_choice(win, cx);
    }
}

impl Unlock {
    // Reinstalling or explicitly reopening setup can present the welcome
    // screen for an encrypted library. Check protection only after a choice.
    fn open_after_choice(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        match self.request.opening_protected() {
            Ok(false) => self.submit(win, cx),
            Ok(true) => {
                self.busy = true;
                self.opening = true;
                Self::queue_open(win, cx);
                cx.notify();
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn queue_open(win: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let start = move |win: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| {
                if view.opening {
                    view.busy = false;
                    view.submit(win, cx);
                }
            });
        };
        // DPAPI cannot prompt. Opening must not depend on Windows delivering
        // two more frames to an idle, minimized or occluded window.
        #[cfg(windows)]
        win.defer(cx, start);
        // Show the explanation before macOS can display a Keychain prompt.
        #[cfg(not(windows))]
        win.on_next_frame(move |win, _| win.on_next_frame(start));
    }

    fn new(
        request: Launch,
        first: anyhow::Result<FirstFrame>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(all(windows, feature = "dock-filter"))]
        if let Some(path) = request.owned_profile() {
            crate::density::restore(path, win, cx);
        }
        let lang = request.language();
        let focus = cx.focus_handle();
        focus.focus(win, cx);
        let welcome = matches!(first, Ok(FirstFrame::Welcome));
        let opening = matches!(first, Ok(FirstFrame::Opening));
        let recover = first.as_ref().is_err_and(locked);
        if opening {
            Self::queue_open(win, cx);
        }
        if welcome {
            let lookup = request.clone();
            let found = cx.background_spawn(async move { lookup.import_available() });
            cx.spawn(async move |owner, cx| {
                if found.await {
                    let _ = owner.update(cx, |view, cx| {
                        if view.welcome && !view.busy {
                            view.offer_import = true;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        let mut view = Self {
            profile_busy: first.as_ref().is_err_and(profile_busy),
            offer_import: false,
            palette: Palette::new(false),
            appearance: Appearance::default(),
            languages: false,
            welcome,
            opening,
            #[cfg(windows)]
            progress: Default::default(),
            choice: None,
            lang,
            focus,
            password_button: cx.focus_handle(),
            #[cfg(feature = "test-channel")]
            original: request.selected_original(),
            #[cfg(feature = "test-channel")]
            window: win.window_handle().window_id(),
            previous_library: request.previous_library(),
            request,
            password: None,
            busy: opening,
            recover,
            notification: None,
            error: first.err().filter(|_| !recover).map(|e| e.to_string()),
        };
        if recover {
            view.form(true, win, cx);
        }
        view
    }

    fn restore_previous_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = self.previous_library.clone().filter(|_| !self.busy) else {
            return;
        };
        self.form(false, win, cx);
        self.busy = true;
        let request = self.request.clone();
        let task = cx.background_spawn(async move { request.restore_previous_library(&previous) });
        cx.spawn_in(win, async move |this, cx| {
            let result = task.await;
            let _ = cx.update(|win, cx| {
                let _ = this.update(cx, |view, cx| {
                    view.busy = false;
                    if result.is_ok() {
                        view.previous_library = view.request.previous_library();
                        view.recover = false;
                        view.open_after_choice(win, cx);
                    } else {
                        view.error = Some(view.lang.t(
                            "Не удалось открыть предыдущую папку. Проверьте, что она доступна.",
                            "Could not open the previous folder. Check that it is available.",
                        ).into());
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    #[cfg(feature = "test-channel")]
    fn return_to_test(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || !self.original
            || !self.request.selected_original()
            || !win.is_window_active()
            || win.window_handle().window_id() != self.window
            || win.root::<Self>().flatten().is_none()
        {
            return;
        }
        self.form(false, win, cx);
        if let Err(e) = self.request.return_to_test() {
            self.error = Some(e.to_string());
            cx.notify();
            return;
        }
        self.recover = false;
        self.lang = self.request.language();
        self.original = false;
        self.open_after_choice(win, cx);
    }

    fn form(&mut self, show: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        self.password = None;
        if show {
            let l = self.lang;
            let name = l.t("Пароль Resona", "Resona password");
            let field = cx.new(|cx| {
                Editor::new(String::new(), name.into(), false, cx)
                    .label(name)
                    .sensitive()
            });
            cx.subscribe_in(&field, win, |view, _, event, win, cx| match event {
                EditorEvent::Submit => view.submit(win, cx),
                EditorEvent::Escape => view.cancel_password(win, cx),
                EditorEvent::Change => {
                    view.error = None;
                    cx.notify();
                }
            })
            .detach();
            field.focus_handle(cx).focus(win, cx);
            self.password = Some(field);
        } else {
            self.focus.focus(win, cx);
        }
        cx.notify();
    }

    fn cancel_password(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.busy {
            self.form(false, win, cx);
            self.password_button.focus(win, cx);
        }
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let password = self
            .password
            .as_ref()
            .map(|field| field.read(cx).value().to_owned());
        self.try_open(password, win, cx);
    }

    fn try_open(&mut self, password: Option<String>, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(value) = password.as_ref() {
            if value.trim().is_empty() {
                return;
            }
            if value.encode_utf16().count() > 4096 {
                self.error = Some(
                    self.lang
                        .t(
                            "Пароль длиннее 4096 символов.",
                            "Password exceeds 4096 characters.",
                        )
                        .into(),
                );
                cx.notify();
                return;
            }
        }
        // Retry lock acquisition before deciding whether the library can be
        // opened. A failed launch must not bypass the welcome screen.
        if self.choice.is_none() && !self.recover {
            self.profile_busy = false;
            match self.request.first_frame() {
                Ok(FirstFrame::Welcome) => {
                    self.welcome = true;
                    self.opening = false;
                    self.error = None;
                    cx.notify();
                    return;
                }
                Ok(frame) => self.opening = frame == FirstFrame::Opening,
                Err(error) => {
                    self.profile_busy = profile_busy(&error);
                    self.error = Some(error.to_string());
                    self.opening = false;
                    cx.notify();
                    return;
                }
            }
        }
        let choice = self.choice;
        let request = self.request.clone();
        let manual = password.is_some();
        let task = cx.background_spawn(async move {
            let mut profile = Profile::open(request, password.as_deref())?;
            if let Some(choice) = choice {
                if choice.import {
                    profile.lang = choice.lang;
                } else {
                    profile.start_setup(choice.goal, choice.lang)?;
                }
            }
            Ok::<_, anyhow::Error>(profile)
        });
        self.await_open(task, manual, win, cx);
    }

    #[cfg(windows)]
    fn watch_open(&mut self, cx: &mut Context<Self>) {
        use std::time::{Duration, Instant};
        let mut last_change = Instant::now();
        let watch = cx.spawn(async move |owner, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let result = owner.update(cx, |view, cx| {
                    let copying = *view.request.copying.lock().unwrap();
                    if copying != view.progress.copying {
                        last_change = Instant::now();
                        view.progress.copying = copying;
                        cx.notify();
                    }
                    let slow = last_change.elapsed()
                        >= Duration::from_secs(if copying.is_some() { 60 } else { 10 });
                    if view.progress.slow != slow {
                        view.progress.slow = slow;
                        cx.notify();
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        });
        self.progress = OpeningProgress {
            _watch: Some(watch),
            ..Default::default()
        };
    }

    fn await_open(
        &mut self,
        task: Task<anyhow::Result<Profile>>,
        manual: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let import = self.choice.is_some_and(|choice| choice.import);
        self.busy = true;
        #[cfg(windows)]
        self.watch_open(cx);
        self.error = None;
        self.focus.focus(win, cx);
        cx.notify();
        cx.spawn_in(win, async move |this, cx| {
            let error = match task.await {
                Ok(profile) => {
                    let _ = cx.update(|win, cx| {
                        if win
                            .root::<Self>()
                            .flatten()
                            .is_some_and(|root| root.downgrade() == this)
                        {
                            win.replace_root(cx, |win, cx| {
                                let mut app = Resona::new(profile, win, cx);
                                if import && app.phase == crate::Phase::Welcome {
                                    app.storage.welcome_import = true;
                                    app.begin_library_import(cx);
                                }
                                app
                            });
                        }
                    });
                    return;
                }
                Err(error) => error,
            };
            let _ = cx.update(|win, cx| {
                let _ = this.update(cx, |view, cx| {
                    view.opening = false;
                    view.busy = false;
                    #[cfg(windows)]
                    {
                        view.progress = Default::default();
                    }
                    view.recover = locked(&error);
                    // The imported copy may still refer to the old device's key store.
                    // Prompt immediately after a switch, keeping the previous library accessible.
                    view.form(view.recover, win, cx);
                    view.error = if !view.recover {
                        Some(error.to_string())
                    } else if manual {
                        Some(
                            view.lang
                                .t(
                                    "Пароль не подходит к этой библиотеке.",
                                    "This password does not match the library.",
                                )
                                .into(),
                        )
                    } else {
                        None
                    };
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

impl Render for Unlock {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(matches!(
            win.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let l = self.lang;
        self.palette = p;
        let size = win.viewport_size();
        let screen = div().track_focus(&self.focus);
        #[cfg(all(windows, feature = "dock-filter"))]
        let screen = screen.capture_key_down(cx.listener(|view, event, win, cx| {
            if let Some(path) = view.request.owned_profile() {
                crate::density::handle(path, event, win, cx, view.lang, &mut view.error);
            }
        }));
        let screen = screen
            .child(crate::picker::Panel::exits())
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(crate::style::FONT)
            .text_size(px(14.))
            .line_height(px(22.))
            .bg(p.bg)
            .text_color(p.ink)
            .on_key_down(cx.listener(|view, key: &KeyDownEvent, win, cx| {
                match key.keystroke.key.as_str() {
                    "tab" if view.busy && view.password.is_some() => win.prevent_default(),
                    "tab" if key.keystroke.modifiers.shift => win.focus_prev(cx),
                    "tab" => win.focus_next(cx),
                    "escape" if view.password.is_some() => view.cancel_password(win, cx),
                    "escape" if view.welcome && view.dismiss_notice() => cx.notify(),
                    "escape" if view.welcome => {
                        view.error = None;
                        view.languages = false;
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }));
        #[cfg(windows)]
        let (copying, slow) = (self.progress.copying, self.progress.slow);
        #[cfg(not(windows))]
        let (copying, slow): (Option<(usize, usize)>, bool) = (None, false);
        if self.welcome
            || self.busy
                && !self.opening
                && !self.recover
                && self.choice.is_some()
                && !slow
                && copying.is_none()
        {
            return screen
                .child(self.setup_frame(size, self.welcome(size, cx), cx))
                .children(self.notice_overlay(p, l, size.width, 10, cx));
        }
        // Unlock failures stay inline with the password and recovery actions.
        self.notification = None;
        if self.opening || (self.busy && (!self.recover || slow || copying.is_some())) {
            let quit = l.t("Выйти", "Quit");
            let title = if copying.is_some() {
                l.t(
                    "Копируем библиотеку в «Документы»",
                    "Copying the library to Documents",
                )
            } else {
                l.t("Открываем библиотеку", "Opening the library")
            };
            let explanation = if slow {
                Some(l.t(
                    "Это занимает больше времени, чем обычно. Можно подождать или перезапустить Resona.",
                    "This is taking longer than usual. You can wait or restart Resona.",
                ))
            } else if copying.is_some() {
                Some(l.t(
                    "Проверяем копию. Исходная папка останется на месте.",
                    "Checking the copy. Your original folder will stay where it is.",
                ))
            } else if self.opening && cfg!(target_os = "macos") {
                Some(l.t("Доступ к Связке ключей нужен, чтобы расшифровать записи, тексты и настройки на этом Mac. Пароль проверяет macOS. Resona его не видит.",
                    "Resona needs Keychain access to decrypt your recordings, transcripts and settings on this Mac. Only macOS sees your password."))
            } else {
                None
            };
            return screen
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .child(div().absolute().inset_0().flex().child(drag()))
                .child(
                    div()
                        .id("opening")
                        .role(Role::Status)
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .w(px(380.))
                        .items_center()
                        .text_center()
                        .child(p.mark(true))
                        .child(
                            div()
                                .text_size(px(18.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .when_some(copying, |el, (done, total)| {
                            let text = match l {
                                Language::Ru => format!("Проверено {done} из {total}"),
                                Language::En => format!("Checked {done} of {total}"),
                                Language::Es => format!("Verificados {done} de {total}"),
                                Language::Pt => format!("Verificados {done} de {total}"),
                                Language::Zh => format!("已检查 {done}/{total}"),
                            };
                            el.child(
                                div()
                                    .font_features(crate::style::tabular_numbers())
                                    .child(text),
                            )
                        })
                        .when_some(explanation, |el, text| {
                            el.child(div().text_color(p.muted).child(text))
                        })
                        .child(
                            div()
                                .mt(px(5.))
                                .flex()
                                .gap(px(8.))
                                .child(
                                    p.secondary_button("quit", quit)
                                        .h(px(36.))
                                        .px(px(16.))
                                        .child(quit)
                                        .on_click(|_, win, _| win.remove_window()),
                                )
                                .when(slow, |row| {
                                    let restart = l.t("Перезапустить Resona", "Restart Resona");
                                    row.child(
                                        p.primary(p.control("restart-opening", restart), true)
                                            .h(px(36.))
                                            .px(px(16.))
                                            .child(restart)
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                if view.busy {
                                                    crate::erase::request_relaunch();
                                                    cx.quit();
                                                }
                                            })),
                                    )
                                }),
                        ),
                );
        }
        let manual = self.password.is_some();
        let switched = self.previous_library.is_some();
        let title = if self.profile_busy {
            l.t("Resona уже открыта", "Resona is already open")
        } else if self.recover {
            l.t("Открыть библиотеку", "Unlock library")
        } else {
            l.t("Не удалось открыть библиотеку", "Could not open library")
        };
        let hint = if self.profile_busy {
            l.t(
                "Перейдите в уже открытое окно или завершите другую копию Resona и повторите попытку.",
                "Switch to the open window or quit the other copy of Resona and try again.",
            )
        } else if manual && switched {
            l.t(
                "Для импортированной копии подойдёт пароль исходной библиотеки.",
                "For an imported copy, use the password from the original library.",
            )
        } else if manual {
            l.t(
                "Если вы подключили зашифрованный архив, используйте его пароль.",
                "If you connected an encrypted archive, use its password.",
            )
        } else if self.recover {
            l.t(
                "Используйте пароль библиотеки или сохранённый ключ устройства.",
                "Use the library password or the key saved on this device.",
            )
        } else {
            l.t(
                "Проверьте, что папка библиотеки доступна, и повторите попытку.",
                "Check that the library folder is available and try again.",
            )
        };
        let submit_label = if self.busy {
            l.t("Открываем…", "Opening…")
        } else if manual {
            l.t("Открыть", "Unlock")
        } else if self.recover {
            l.t("Ввести пароль", "Enter password")
        } else {
            l.t("Повторить", "Try again")
        };
        let can_submit = !self.busy
            && self
                .password
                .as_ref()
                .is_none_or(|field| !field.read(cx).value().trim().is_empty());
        let submit = p
            .primary(p.control("submit-unlock", submit_label), can_submit)
            .h(px(ACTION_HEIGHT))
            .px(px(14.))
            .flex_none()
            .whitespace_nowrap()
            .child(submit_label)
            .when(manual, |el| {
                el.tooltip(crate::appearance::hint(
                    l.t(
                        "Введите пароль и нажмите Enter.",
                        "Enter the password and press Return.",
                    ),
                    p,
                ))
            })
            .when(!manual && self.recover, |el| {
                el.track_focus(&self.password_button)
            })
            .when(can_submit, |el| {
                el.on_click(cx.listener(move |view, _, win, cx| {
                    if !manual && view.recover {
                        view.form(true, win, cx);
                    } else {
                        view.submit(win, cx);
                    }
                }))
            });
        let form = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .when_some(self.password.as_ref(), |row, field| {
                row.child(
                    div()
                        .relative()
                        .min_w_0()
                        .flex_1()
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .py(px(6.))
                        .bg(p.panel)
                        .rounded(px(9.))
                        .child(field.clone())
                        .when(self.busy, |el| {
                            el.opacity(0.55).child(div().absolute().inset_0().occlude())
                        }),
                )
            });
        let secondary = |id: &'static str, label: &'static str, description: &'static str| {
            let glyph: &'static [u8] = if id == "retry-automatic" {
                include_bytes!("../art/RotateCcw.svg")
            } else {
                include_bytes!("../art/ArrowLeft.svg")
            };
            p.button(id, label)
                .h(px(ACTION_HEIGHT))
                .px(px(8.))
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.muted)
                .child(crate::style::icon(glyph, 14.))
                .flex_none()
                .whitespace_nowrap()
                .child(label)
                .tooltip(crate::appearance::hint(description, p))
                .when(self.busy, |el| {
                    el.opacity(0.5).cursor_default().tab_stop(false)
                })
        };
        let alternatives =
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap(px(8.))
                .when(switched, |row| {
                    let back = secondary(
                        "restore-previous-library",
                        if manual {
                            l.t("Прежняя библиотека", "Previous library")
                        } else {
                            l.t("Назад", "Back")
                        },
                        l.t(
                            "Снова открыть библиотеку, которой вы пользовались до переключения.",
                            "Reopen the library you used before switching.",
                        ),
                    );
                    row.child(back.when(!self.busy, |el| {
                        el.on_click(
                            cx.listener(|view, _, win, cx| view.restore_previous_library(win, cx)),
                        )
                    }))
                });
        #[cfg(feature = "test-channel")]
        let alternatives = alternatives.when(!switched && self.original, |row| {
            row.child(
                secondary(
                    "return-test",
                    if manual {
                        l.t("К тестовой библиотеке", "Back to Test library")
                    } else {
                        l.t("Назад", "Back")
                    },
                    l.t(
                        "Открыть отдельную библиотеку Resona Test.",
                        "Open the separate Resona Test library.",
                    ),
                )
                .when(!self.busy, |el| {
                    el.on_click(cx.listener(|view, _, win, cx| view.return_to_test(win, cx)))
                }),
            )
        });
        // The password form for a switched library has one way back.
        // Escape still offers a device-key retry without leaving the library.
        let has_return = switched;
        #[cfg(feature = "test-channel")]
        let has_return = has_return || self.original;
        let show_retry = self.recover && (!manual || !has_return);
        let alternatives = alternatives.when(show_retry, |row| {
            row.child(
                secondary(
                    "retry-automatic",
                    l.t("Открыть ключом", "Use device key"),
                    l.t(
                        "Повторить попытку с ключом, сохранённым на этом устройстве.",
                        "Try again with the key saved on this device.",
                    ),
                )
                .when(!self.busy, |el| {
                    el.on_click(cx.listener(|view, _, win, cx| view.try_open(None, win, cx)))
                }),
            )
        });
        // Without an input both ways of unlocking belong to one row.
        let (form, alternatives) = if manual {
            (
                form.child(submit),
                (has_return || show_retry).then_some(alternatives),
            )
        } else {
            (alternatives.child(submit.ml_auto()), None)
        };
        let body = div()
            .flex()
            .flex_col()
            .w((size.width - px(52.)).min(px(440.)))
            .p(px(20.))
            .rounded(px(22.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_color(p.muted).child(hint)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.appearance.observe("unlock-form", form))
                    .when_some(
                        self.error.as_ref().filter(|_| !self.profile_busy),
                        |group, error| {
                            group.child(crate::scrollbar::vertical(
                                "unlock-status-scroll",
                                div().w_full(),
                                div()
                                    .id("unlock-error")
                                    .role(Role::Alert)
                                    .max_h(px(66.))
                                    .text_color(rgb(if p.ink.l > 0.5 {
                                        0xff767e
                                    } else {
                                        0xce3844
                                    }))
                                    .child(error.clone()),
                                p.ink,
                            ))
                        },
                    ),
            )
            .when_some(alternatives, |body, actions| {
                body.child(self.appearance.observe("unlock-alternatives", actions))
            });
        screen.child(self.setup_frame(size, body, cx))
    }
}

#[cfg(all(
    test,
    any(
        windows,
        all(target_os = "macos", feature = "test-channel", feature = "gpu-probe")
    )
))]
impl Unlock {
    fn checked_recovery_actions(&self, win: &Window) -> anyhow::Result<[Bounds<Pixels>; 2]> {
        let bounds = [
            self.appearance.observed_bounds("unlock-alternatives", 0),
            self.appearance.observed_bounds("unlock-form", 1),
        ];
        let [Some(previous), Some(unlock)] = bounds else {
            anyhow::bail!("expected actions for a locked copy, got {bounds:?}");
        };
        anyhow::ensure!(
            self.appearance
                .observed_bounds("unlock-alternatives", 1)
                .is_none()
        );
        let bounds = [previous, unlock];
        let inner_edge = (win.viewport_size().width - px(440.)) / 2. + px(20.);
        anyhow::ensure!(
            bounds.iter().all(|button| {
                button.size.height == px(ACTION_HEIGHT)
                    && button.left() >= inner_edge - px(1.)
                    && button.right() <= win.viewport_size().width - inner_edge + px(1.)
                    && button.top() >= px(52.)
                    && button.bottom() <= win.viewport_size().height
            }) && unlock.bottom() + px(16.) <= previous.top(),
            "library recovery actions are not grouped within the card: {bounds:?}"
        );
        Ok(bounds)
    }
}
