use crate::{Phase, Resona, profile::PRODUCT};
use gpui::{prelude::*, *};
use resona_platform::{Panel, Surface, present};
use std::time::{Duration, Instant};
mod geometry;
#[cfg(all(test, windows, feature = "gpu-probe"))]
mod render_test;

#[cfg(not(test))]
use resona_platform::Reminder;

// Keep native banners off the user's desktop in the hidden GPUI fixtures.
#[cfg(test)]
pub(crate) struct Reminder {
    pub(crate) body: String,
    pub(crate) activate: Box<dyn Fn()>,
}

#[cfg(test)]
impl Reminder {
    fn show(_: &str, _: &str, body: &str, activate: impl Fn() + 'static) -> Result<Self, ()> {
        Ok(Self {
            body: body.into(),
            activate: Box::new(activate),
        })
    }

    fn dictation_model(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + 'static,
    ) -> Result<Self, ()> {
        Self::show(app, title, body, activate)
    }
}

pub struct Windows {
    library: AnyWindowHandle,
    mini: Option<AnyWindowHandle>,
    opening: bool,
    temporary: bool,
    reminder: Option<(Reminder, Task<()>)>,
    reminder_generation: u64,
    model_notice: Option<(Reminder, Task<()>, Instant)>,
    #[cfg(windows)]
    tray_notice: Option<(resona_platform::Reminder, Task<()>)>,
    quitting: bool,
    pub prefer_mini: bool,
    pub below: bool,
    pub glass: bool,
    pub(crate) recording_size: Size<Pixels>,
    #[cfg(target_os = "macos")]
    material: resona_platform::LibraryBackdrop,
    backdrop: Option<(bool, bool)>,
    translucent: bool,
}

impl Windows {
    #[cfg(test)]
    pub(crate) fn model_notification(&self) -> Option<&Reminder> {
        self.model_notice.as_ref().map(|(notice, ..)| notice)
    }

    #[cfg(test)]
    pub(crate) fn quiet_notification(&self) -> Option<&Reminder> {
        self.reminder.as_ref().map(|(notice, ..)| notice)
    }

    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        not(test),
        not(feature = "installed"),
        feature = "gpu-probe",
        feature = "test-channel"
    ))]
    pub(crate) fn probe_mini(&self) -> Option<AnyWindowHandle> {
        self.mini
    }

    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        not(test),
        not(feature = "installed"),
        feature = "gpu-probe",
        feature = "test-channel"
    ))]
    pub(crate) fn probe_close_mini(&mut self, cx: &mut App) {
        self.remove_mini(cx);
    }

    pub fn new(win: &Window) -> Self {
        Self {
            library: win.window_handle(),
            mini: None,
            opening: false,
            temporary: false,
            reminder: None,
            reminder_generation: 0,
            model_notice: None,
            #[cfg(windows)]
            tray_notice: None,
            quitting: false,
            prefer_mini: false,
            below: false,
            glass: false,
            recording_size: geometry::DEFAULT,
            #[cfg(target_os = "macos")]
            material: Default::default(),
            backdrop: None,
            translucent: false,
        }
    }
    pub fn mini_visible(&self) -> bool {
        self.opening || self.mini.is_some()
    }

    pub fn owns_library(&self, id: WindowId) -> bool {
        self.library.window_id() == id
    }

    pub fn update_backdrop(&mut self, win: &Window, requested: bool, dark: bool) {
        if self.backdrop == Some((requested, dark)) {
            return;
        }
        self.backdrop = Some((requested, dark));
        #[cfg(windows)]
        {
            if requested {
                // The staged backend keeps the library's alpha channel clear
                // for this DWM material without enabling a second blur.
                win.set_background_appearance(WindowBackgroundAppearance::Blurred);
            }
            self.translucent = resona_platform::library_backdrop(win, requested, dark);
        }
        #[cfg(target_os = "macos")]
        {
            if requested {
                win.set_background_appearance(WindowBackgroundAppearance::Transparent);
            }
            self.translucent = self.material.update(win, requested, dark);
        }
        if !self.translucent {
            win.set_background_appearance(WindowBackgroundAppearance::Opaque);
        }
    }

    fn remove_mini(&mut self, cx: &mut App) {
        self.opening = false;
        self.temporary = false;
        if let Some(mini) = self.mini.take() {
            cx.defer(move |cx| {
                let _ = mini.update(cx, |_, win, _| win.remove_window());
            });
        }
    }

    fn set_library(&self, show: bool, cx: &mut App) {
        let library = self.library;
        cx.defer(move |cx| {
            let _ = library.update(cx, |_, win, cx| {
                let _ = present(win, show);
                if show {
                    win.refresh();
                    win.activate_window();
                    cx.activate(true);
                }
            });
        });
    }
}
impl Resona {
    #[cfg(windows)]
    fn show_tray_notice(&mut self, cx: &mut Context<Self>) {
        let (send, action) = async_channel::bounded(1);
        // Dismiss a prior notice before reusing its tag. Quiet reminders have
        // a separate lifetime and must still open the recording workspace.
        self.windows.tray_notice = None;
        let Ok(notice) = resona_platform::Reminder::hidden_in_tray(
            crate::profile::APP_ID,
            PRODUCT,
            self.lang.t(
                "Приложение скрыто в трее. Нажмите, чтобы открыть.",
                "Hidden in the system tray. Click to reopen.",
            ),
            move || {
                let _ = send.try_send(());
            },
        ) else {
            return;
        };
        let library = self.windows.library;
        let task = cx.spawn(async move |owner, cx| {
            if action.recv().await.is_ok() {
                let _ = library.update(cx, |_, win, cx| {
                    let _ = owner.update(cx, |app, cx| {
                        if !app.windows.quitting && app.windows.tray_notice.is_some() {
                            app.show_library(win, cx);
                        }
                    });
                });
            }
        });
        // Dismissing or replacing a toast also cancels a queued activation.
        self.windows.tray_notice = Some((notice, task));
    }

    pub(crate) fn clear_model_notice(&mut self) {
        self.windows.model_notice = None;
    }

    pub(crate) fn show_model_notice(&mut self, message: &str, cx: &mut Context<Self>) {
        if self.windows.quitting
            || self
                .windows
                .model_notice
                .as_ref()
                .is_some_and(|(_, _, shown)| shown.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        self.clear_model_notice();
        let (send, action) = async_channel::bounded(1);
        let Ok(notice) = Reminder::dictation_model(
            crate::profile::APP_ID,
            self.lang.t("Диктовка", "Dictation"),
            message,
            move || {
                let _ = send.try_send(());
            },
        ) else {
            return;
        };
        let library = self.windows.library;
        let task = cx.spawn(async move |owner, cx| {
            if action.recv().await.is_ok() {
                let _ = library.update(cx, |_, win, cx| {
                    let _ = owner.update(cx, |app, cx| {
                        if !app.windows.quitting
                            && app.windows.model_notice.is_some()
                            && app.phase == Phase::Library
                            && !app.erase.busy()
                        {
                            if !cfg!(test) {
                                app.show_library(win, cx);
                            }
                            app.open_dictation_models(win, cx);
                        }
                    });
                });
            }
        });
        self.windows.model_notice = Some((notice, task, Instant::now()));
    }

    pub(crate) fn quiet_changed(&mut self, cx: &mut Context<Self>) {
        self.windows.reminder_generation = self.windows.reminder_generation.wrapping_add(1);
        let generation = self.windows.reminder_generation;
        self.windows.reminder = None;
        if self.quiet_prompt().is_none() {
            if self.windows.temporary {
                self.windows.remove_mini(cx);
            }
            return;
        }
        if self.windows.quitting {
            return;
        }
        // Always notify, even while the library or the recorder has focus.
        // Keep the existing in-app controls usable if notifications are denied.
        self.quiet_notice(generation, cx);
        if cfg!(test) {
            return;
        }
        let library = self.windows.library;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = library.update(cx, |_, win, cx| {
                let _ = owner.update(cx, |app, cx| {
                    if app.windows.reminder_generation != generation
                        || app.quiet_prompt().is_none()
                        || app.windows.quitting
                    {
                        return;
                    }
                    if !resona_platform::visible(win) && !app.windows.opening {
                        if let Some(mini) = app.windows.mini {
                            let _ = mini.update(cx, |_, win, _| {
                                if !resona_platform::visible(win) {
                                    let _ = resona_platform::present_inactive(win);
                                }
                            });
                        } else {
                            app.open_compact(false, true, win, cx);
                        }
                    }
                });
            });
        });
    }

    fn quiet_notice(&mut self, generation: u64, cx: &mut Context<Self>) {
        let (send, action) = async_channel::bounded(1);
        let l = self.lang;
        let notice = Reminder::show(
            crate::profile::APP_ID,
            l.t("Продолжать запись встречи?", "Keep recording this meeting?"),
            l.t(
                "Давно не слышно речи. Откройте Resona, чтобы продолжить или сохранить встречу.",
                "No speech detected for a while. Open Resona to continue or save your meeting.",
            ),
            move || {
                let _ = send.try_send(());
            },
        );
        // A disabled system notification must never interrupt the recorder.
        let Ok(notice) = notice else { return };
        let task = cx.spawn(async move |owner, cx| {
            if action.recv().await.is_ok() {
                let _ = owner.update(cx, |app, cx| {
                    if app.windows.reminder_generation != generation
                        || app.quiet_prompt().is_none()
                        || app.windows.quitting
                    {
                        return;
                    }
                    let surface = app.windows.mini.unwrap_or(app.windows.library);
                    let _ = surface.update(cx, |_, win, cx| {
                        let _ = present(win, true);
                        win.activate_window();
                        cx.activate(true);
                    });
                });
            }
        });
        self.windows.reminder = Some((notice, task));
    }

    pub fn library_tint(&self) -> Hsla {
        let dark = self.palette.ink.l > 0.5;
        let alpha = match (self.windows.translucent, cfg!(windows), dark) {
            (false, _, _) => 1.,
            (true, true, false) => 0.94,
            (true, true, true) => 0.73,
            (true, false, false) => 0.42,
            (true, false, true) => 0.59,
        };
        self.palette.bg.opacity(alpha)
    }

    pub fn library_material(&mut self, win: &Window) {
        let dark = self.palette.ink.l > 0.5;
        let requested = self.phase == Phase::Library
            && self.profile.library.settings()["glass"] == true
            && !resona_platform::preferences::current().reduce_transparency;
        self.windows.update_backdrop(win, requested, dark);
        if self.windows.translucent {
            self.palette = self.palette.with_glass();
        }
    }
    pub fn show_library(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            self.windows.tray_notice = None;
        }
        self.windows.prefer_mini = false;
        self.leave_recording_window(cx);
        self.close_audio_sources(cx);
        self.windows.remove_mini(cx);
        self.windows.set_library(true, cx);
        cx.notify();
    }

    pub fn hide_windows(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.tray.installed() {
            self.show_library(win, cx);
            return;
        }
        self.leave_recording_window(cx);
        self.close_audio_sources(cx);
        self.windows.remove_mini(cx);
        self.windows.set_library(false, cx);
        cx.notify();
    }

    pub fn close_to_tray(&self) -> bool {
        self.phase == Phase::Library
            && self.profile.library.settings()["quitToTray"] != false
            && self.tray.installed()
    }

    pub fn request_close(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.erase.busy() {
            return false;
        }
        if self.close_to_tray() {
            if self.commit_inline(cx) && self.flush_note(cx) {
                #[cfg(windows)]
                let notify = !cfg!(test)
                    && self.windows.owns_library(win.window_handle().window_id())
                    && resona_platform::visible(win);
                self.hide_windows(win, cx);
                #[cfg(windows)]
                if notify {
                    self.show_tray_notice(cx);
                }
            }
            return false;
        }
        if self.can_close(cx) {
            self.windows.remove_mini(cx);
            self.indicator = None;
            true
        } else {
            false
        }
    }

    pub fn request_quit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.erase.busy() || self.windows.quitting {
            return;
        }
        if self.can_close(cx) {
            self.windows.remove_mini(cx);
            cx.quit();
        } else if self.busy() || self.asr.is_some() {
            self.windows.quitting = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let Ok(done) = this.update(cx, |app, cx| {
                        if app.busy() || app.asr.is_some() {
                            return false;
                        }
                        app.windows.quitting = false;
                        if app.can_close(cx) {
                            cx.quit();
                        } else {
                            app.windows.set_library(true, cx);
                        }
                        true
                    }) else {
                        break;
                    };
                    if done {
                        break;
                    }
                }
            })
            .detach();
        } else {
            self.show_library(win, cx);
        }
    }

    pub fn open_mini(&mut self, anchor: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.windows.temporary {
            self.windows.temporary = false;
            self.windows.prefer_mini = true;
            if let Some(mini) = self.windows.mini {
                cx.defer(move |cx| {
                    let _ = mini.update(cx, |_, win, cx| {
                        win.activate_window();
                        cx.activate(true);
                    });
                });
            }
        }
        self.open_compact(anchor, false, win, cx);
    }

    fn open_compact(
        &mut self,
        anchor: bool,
        temporary: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.windows.mini_visible() || self.phase != Phase::Library {
            return;
        }
        let prefs = self.profile.library.settings();
        if self.recording_state().is_none()
            && prefs["meetingsEnabled"] == false
            && prefs["voiceNotesEnabled"] == false
        {
            self.show_library(win, cx);
            return;
        }
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        self.leave_recording_window(cx);
        self.close_audio_sources(cx);
        self.windows.opening = true;
        self.windows.temporary = temporary;
        if !temporary {
            self.windows.prefer_mini = true;
        }
        let display = win.display(cx).or_else(|| cx.primary_display());
        let area = display
            .as_ref()
            .map(|d| d.visible_bounds())
            .unwrap_or_default();
        self.windows.recording_size =
            geometry::constrain(geometry::read(self.profile.path()), area.size);
        let (size, _) = self.compact_geometry();
        let mut origin = point(
            area.center().x - size.width / 2.,
            area.bottom() - size.height - px(18.),
        );
        if anchor {
            let right = if cfg!(windows) {
                if win.viewport_size().width <= px(780.) {
                    px(138.)
                } else {
                    px(146.)
                }
            } else {
                px(34.)
            };
            // The button is in zoomed client units. The detached recorder is
            // positioned in native display units and keeps its own dimensions.
            let button = point(win.viewport_size().width - right, px(26.));
            #[cfg(all(windows, feature = "dock-filter"))]
            let button = button * win.resona_ui_scale();
            let center = win.bounds().origin + button;
            origin.x = center.x - size.width / 2.;
            origin.y = if center.y + px(24.) + size.height <= area.bottom() {
                center.y + px(24.)
            } else {
                center.y - size.height - px(24.)
            };
        }
        origin.x = origin
            .x
            .clamp(area.left(), area.left().max(area.right() - size.width));
        origin.y = origin
            .y
            .clamp(area.top(), area.top().max(area.bottom() - size.height));
        self.windows.below = origin.y - area.top() < px(292.)
            && area.bottom() - (origin.y + size.height) > origin.y - area.top();
        let options = WindowOptions {
            inactive_frame_interval: crate::motion::INACTIVE_FRAME_INTERVAL,
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size))),
            window_background: WindowBackgroundAppearance::Transparent,
            titlebar: None,
            app_owns_titlebar_drag: true,
            kind: WindowKind::PopUp,
            focus: false,
            show: false,
            is_resizable: false,
            is_minimizable: false,
            is_movable: true,
            ..Default::default()
        };
        let owner = cx.weak_entity();
        let opening = cx.open_window(options, move |win, cx| {
            win.set_window_title(&format!("{PRODUCT} · Compact"));
            let on_close = owner.clone();
            win.on_window_should_close(cx, move |win, cx| {
                let _ = on_close.update(cx, |app, cx| app.hide_windows(win, cx));
                false
            });
            cx.new(|cx| Mini::new(owner, win, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(handle) if app.windows.opening => {
                    app.windows.opening = false;
                    let shown = handle
                        .update(cx, |_view, win, _| -> anyhow::Result<()> {
                            #[cfg(all(test, windows, feature = "gpu-probe"))]
                            {
                                let frame = win.render_to_image()?;
                                _view.first = Some(resona_platform::probe::verify_initial(
                                    win,
                                    frame.width(),
                                    frame.as_raw(),
                                    &app.compact_geometry().1,
                                )?);
                            }
                            if app.windows.temporary {
                                resona_platform::present_inactive(win)?;
                            } else {
                                present(win, true)?;
                            }
                            Ok(())
                        })
                        .and_then(|result| result);
                    if let Err(error) = shown {
                        let _ = handle.update(cx, |_, win, _| win.remove_window());
                        app.windows.prefer_mini = false;
                        app.windows.temporary = false;
                        app.error = Some(error.to_string());
                        app.windows.set_library(true, cx);
                        cx.notify();
                        return;
                    }
                    app.windows.mini = Some(handle.into());
                    app.windows.set_library(false, cx);
                    cx.notify();
                }
                Ok(handle) => {
                    let _ = handle.update(cx, |_, win, _| win.remove_window());
                }
                Err(e) => {
                    app.windows.opening = false;
                    app.windows.prefer_mini = false;
                    app.error = Some(e.to_string());
                    app.windows.set_library(true, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

struct Mini {
    #[cfg(all(test, windows, feature = "gpu-probe"))]
    first: Option<resona_platform::probe::FirstPresentation>,
    owner: WeakEntity<Resona>,
    surface: Surface,
    layout: Option<Panel>,
    motion: crate::motion::SurfaceMotion,
    last_menu: Option<resona_audio::Kind>,
    progress_width: Option<f64>,
    last_meter: Option<crate::compact::LastMeter>,
    #[cfg(all(test, windows, feature = "gpu-probe"))]
    last_frame: Option<crate::compact::Layout>,
    display_changed: bool,
    focus: FocusHandle,
    resize_focus: FocusHandle,
    resizing: Option<(Point<Pixels>, Size<Pixels>)>,
    recording_host: Size<Pixels>,
}

impl Mini {
    fn resize_to(&mut self, requested: Size<Pixels>, win: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let area = win
            .display(cx)
            .or_else(|| cx.primary_display())
            .map(|d| d.visible_bounds());
        let available = area.map_or(requested, |area| {
            size(
                area.right() - win.bounds().left(),
                area.bottom() - win.bounds().top(),
            )
        });
        let dimensions = geometry::constrain(requested, available);
        owner.update(cx, |app, cx| {
            app.windows.recording_size = dimensions;
            self.layout = Some(Panel {
                width: f32::from(dimensions.width) as i32,
                height: f32::from(dimensions.height) as i32,
                pinned: app.profile.library.settings()["pinned"] != false,
                taskbar: app.recording_state().is_some(),
                below: app.windows.below,
            });
            cx.notify();
        });
        // Direct manipulation follows the pointer immediately. The next
        // fold starts from this exact silhouette, with the usual animation.
        self.motion = Default::default();
        if let Err(error) = resona_platform::resize_panel(
            win,
            f64::from(f32::from(dimensions.width)),
            f64::from(f32::from(dimensions.height)),
        ) {
            owner.update(cx, |app, cx| {
                app.error = Some(error.to_string());
                cx.notify();
            });
        }
        let handle = win.window_handle();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, win, cx| win.bounds_changed(cx));
        });
        cx.notify();
    }

    fn resize_drag(&mut self, event: &MouseMoveEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some((pointer, dimensions)) = self.resizing else {
            return;
        };
        if event.pressed_button == Some(MouseButton::Left) {
            self.resize_to(
                size(
                    dimensions.width + event.position.x - pointer.x,
                    dimensions.height + event.position.y - pointer.y,
                ),
                win,
                cx,
            );
        } else {
            self.resize_end(win, cx);
        }
        cx.stop_propagation();
    }

    fn resize_end(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.resizing.take().is_none() {
            return;
        }
        if let Some(owner) = self.owner.upgrade() {
            owner.update(cx, |app, cx| {
                if let Err(error) = geometry::write(app.profile.path(), app.windows.recording_size)
                {
                    app.error = Some(error.to_string());
                    cx.notify();
                }
            });
        }
    }

    fn resize_release(&mut self, event: &MouseUpEvent, win: &mut Window, cx: &mut Context<Self>) {
        if let Some((pointer, dimensions)) = self.resizing {
            // Mouse release can arrive without a final move notification.
            self.resize_to(
                size(
                    dimensions.width + event.position.x - pointer.x,
                    dimensions.height + event.position.y - pointer.y,
                ),
                win,
                cx,
            );
            self.resize_end(win, cx);
            cx.stop_propagation();
        }
    }

    fn resize_handle(
        &self,
        panel: resona_platform::Island,
        palette: crate::Palette,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let target = geometry::grip(panel);
        palette
            .control("compact-resize", label)
            .track_focus(&self.resize_focus)
            .tooltip(crate::appearance::hint(label, palette))
            .absolute()
            // Footer buttons end 12 px above the surface bottom. Keep the
            // complete corner target below them so it cannot intercept Stop.
            .left(target.left())
            .top(target.top())
            .w(target.size.width)
            .h(target.size.height)
            .rounded(px(2.))
            .cursor(CursorStyle::ResizeUpLeftDownRight)
            .text_color(palette.muted)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, win, cx| {
                    view.resize_focus.focus(win, cx);
                    view.resizing = Some((event.position, win.viewport_size()));
                    cx.stop_propagation();
                }),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, win, cx| {
                let delta = if event.keystroke.modifiers.shift {
                    px(40.)
                } else {
                    px(10.)
                };
                let mut dimensions = win.viewport_size();
                match event.keystroke.key.as_str() {
                    "left" => dimensions.width -= delta,
                    "right" => dimensions.width += delta,
                    "up" => dimensions.height -= delta,
                    "down" => dimensions.height += delta,
                    _ => return,
                }
                view.resizing = Some((point(px(0.), px(0.)), dimensions));
                view.resize_to(dimensions, win, cx);
                view.resize_end(win, cx);
                cx.stop_propagation();
            }))
    }

    fn new(owner: WeakEntity<Resona>, win: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some(app) = owner.upgrade() {
            cx.observe(&app, |_, _, cx| cx.notify()).detach();
            cx.observe_release_in(&app, win, |_, _, win, _| win.remove_window())
                .detach();
        }
        let focus = cx.focus_handle();
        focus.focus(win, cx);
        cx.observe_window_display(win, |view, _, cx| {
            view.display_changed = true;
            cx.notify();
        })
        .detach();
        Self {
            #[cfg(all(test, windows, feature = "gpu-probe"))]
            first: None,
            owner,
            surface: Surface::default(),
            focus,
            layout: None,
            motion: Default::default(),
            last_menu: None,
            progress_width: None,
            last_meter: None,
            #[cfg(all(test, windows, feature = "gpu-probe"))]
            last_frame: None,
            display_changed: false,
            resize_focus: cx.focus_handle().tab_stop(true),
            resizing: None,
            recording_host: geometry::DEFAULT,
        }
    }

    fn configure(
        &mut self,
        app: &mut Resona,
        win: &mut Window,
        cx: &mut App,
    ) -> std::io::Result<crate::compact::Layout> {
        if self.display_changed {
            let area = win
                .display(cx)
                .or_else(|| cx.primary_display())
                .map(|d| d.visible_bounds());
            if let Some(area) = area {
                app.windows.recording_size =
                    geometry::constrain(geometry::read(app.profile.path()), area.size);
            }
        }
        let target = app.compact_layout();
        if app.compact.is_recording() {
            self.recording_host = target.size;
        } else {
            self.resizing = None;
        }
        let menu = app.source_menu_kind();
        let open = |key: &'static str, present: bool| {
            #[cfg(feature = "dock-filter")]
            if !resona_platform::preferences::current().reduce_motion {
                return win.resona_popup_progress(key.into(), present);
            }
            let _ = key;
            if present { 1. } else { 0. }
        };
        let menu_t = open("mini-menu", menu.is_some());
        let progress_t = open("mini-progress", target.progress.is_some());
        if menu.is_some() || menu_t == 0. {
            self.last_menu = menu;
        }
        if target.progress.is_some() || progress_t == 0. {
            self.progress_width = target.progress.map(|r| r.width);
        }
        let mut frame = app.compact_layout_for(self.last_menu, self.progress_width);
        let progress = self
            .motion
            .frame(&mut frame.panel, crate::motion::Transition::Recorder);
        if progress < 1. {
            win.request_animation_frame();
            frame.position_moving_panel(
                app.windows.below,
                self.motion.changing_height(),
                self.recording_host,
            );
        }
        let size = frame.size;
        let prefs = app.profile.library.settings();
        let mut layout = Panel {
            width: f32::from(size.width) as i32,
            height: f32::from(size.height) as i32,
            pinned: prefs["pinned"] != false,
            taskbar: app.recording_state().is_some(),
            below: app.windows.below,
        };
        if self.display_changed || self.layout != Some(layout) {
            let below = if self.resizing.is_some() {
                app.windows.below
            } else {
                resona_platform::place(win, layout)?
            };
            // Native placement can deliver the resize synchronously while
            // the window is borrowed for render. Read back the client size
            // after this frame so newly exposed controls have live hitboxes.
            if win.viewport_size() != size {
                let handle = win.window_handle();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, win, cx| win.bounds_changed(cx));
                });
            }
            if app.windows.below != below {
                app.windows.below = below;
                layout.below = below;
                if progress < 1. {
                    frame.position_moving_panel(
                        below,
                        self.motion.changing_height(),
                        self.recording_host,
                    );
                } else {
                    frame = app.compact_layout_for(self.last_menu, self.progress_width);
                }
            }
            self.layout = Some(layout);
            self.display_changed = false;
        }
        let requested =
            prefs["glass"] == true && !resona_platform::preferences::current().reduce_transparency;
        // Keep the host in place through the last exit frame. The native
        // material must follow the same pivot as the painted accessory.
        let mut visible = frame;
        let project = |r: &mut resona_platform::Island, t: f32, x: f64, y: f64| {
            let scale = f64::from(1. - crate::motion::ACCESSORY_SHRINK * (1. - t));
            r.left += x * r.width * (1. - scale);
            r.top += y * r.height * (1. - scale);
            r.width *= scale;
            r.height *= scale;
            r.radius *= scale;
            r.opacity = f64::from(1. - (1. - t).powi(2));
        };
        if let Some(menu) = &mut visible.menu {
            project(menu, menu_t, 1., if app.windows.below { 0. } else { 1. });
        }
        if let Some(pill) = &mut visible.progress {
            project(pill, progress_t, 0.5, 0.5);
        }
        let rects = visible.regions(app.compact.is_recording());
        app.windows.glass = self.surface.apply(win, &rects, requested)?;
        #[cfg(all(test, windows, feature = "gpu-probe"))]
        {
            self.last_frame = Some(frame);
        }
        Ok(frame)
    }
}

impl Render for Mini {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let resize_owner = cx.weak_entity();
        let mut resize = None;
        let content = owner.update(cx, |app, cx| {
            let frame = match self.configure(app, win, cx) {
                Ok(frame) => frame,
                Err(e) => {
                    app.error = Some(e.to_string());
                    app.show_library(win, cx);
                    return div();
                }
            };
            let library_palette = app.palette;
            if let Some(meter) = app.compact.last_meter() {
                self.last_meter = Some(meter);
            } else if frame.panel.height <= 58. {
                self.last_meter = None;
            }
            let palette = crate::appearance::palette(&app.profile, win.appearance());
            app.palette = if app.windows.glass {
                palette.with_glass()
            } else {
                palette
            };
            if app.compact.is_recording() && !self.motion.changing_height() {
                resize = Some((
                    frame.panel,
                    app.palette,
                    app.lang.t("Изменить размер окна", "Resize window"),
                ));
            }
            if app.windows.glass && !app.compact.is_recording() {
                // Idle popups have their own clipped OS material. Applying a
                // second GPUI blur would leak the adjacent bar into the menu.
                // During recording the picker overlaps notes and needs the
                // normal in-app backdrop instead.
                app.palette.card = if palette.ink.l > 0.5 {
                    Hsla::from(rgb(0x181818)).opacity(0.44)
                } else {
                    white().opacity(0.34)
                }
                .into();
            }
            let content = Resona::navigation_root(cx)
                .size_full()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|app, key: &KeyDownEvent, win, cx| {
                    match key.keystroke.key.as_str() {
                        "escape" if !app.dismiss_audio_layer(win, cx) => app.show_library(win, cx),
                        "tab" if key.keystroke.modifiers.shift => win.focus_prev(cx),
                        "tab" => win.focus_next(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .font_family(crate::style::FONT)
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(app.palette.ink)
                .child(app.compact_frame(frame, self.last_meter.as_ref(), cx));
            app.palette = library_palette;
            content
        });
        content
            .children(
                resize.map(|(panel, palette, label)| self.resize_handle(panel, palette, label, cx)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, win, _| {
                        // Continue a captured drag beyond the previous host bounds
                        // and above child controls. Hover-only Div listeners stop
                        // receiving motion precisely when the user grows the window.
                        let owner = resize_owner.clone();
                        win.on_mouse_event(move |event: &MouseMoveEvent, phase, win, cx| {
                            if phase.capture() {
                                let _ =
                                    owner.update(cx, |view, cx| view.resize_drag(event, win, cx));
                            }
                        });
                        let owner = resize_owner.clone();
                        win.on_mouse_event(move |event: &MouseUpEvent, phase, win, cx| {
                            if phase.capture() && event.button == MouseButton::Left {
                                let _ = owner
                                    .update(cx, |view, cx| view.resize_release(event, win, cx));
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}
