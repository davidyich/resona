use crate::{
    Resona,
    dictation::{Indicator, OverlayCommand},
};
use gpui::{prelude::*, *};
use resona_platform::{Island, Surface};

#[cfg(all(test, windows, feature = "gpu-probe"))]
mod render_test;

#[cfg(all(
    debug_assertions,
    target_os = "macos",
    not(test),
    feature = "gpu-probe",
    feature = "test-channel",
    not(feature = "installed")
))]
pub(crate) mod mac_probe;

pub struct Signal(Indicator);
impl EventEmitter<(u64, OverlayCommand)> for Signal {}

impl Resona {
    pub fn observe_indicator(&mut self, cx: &mut Context<Self>) {
        cx.observe_self(|app, cx| {
            let Some(status) = app.dictation_indicator() else {
                app.indicator = None;
                app.indicator_fallback = false;
                return;
            };
            if let Some(signal) = &app.indicator {
                if signal.read(cx).0 != status {
                    signal.update(cx, |v, cx| {
                        v.0 = status;
                        cx.notify();
                    });
                }
                return;
            }
            if app.indicator_fallback {
                return;
            }
            let signal = cx.new(|_| Signal(status));
            cx.subscribe(&signal, |app, _, event: &OverlayFailure, cx| {
                app.fallback(event.0, cx)
            })
            .detach();
            cx.subscribe(
                &signal,
                |app, _, (session, cmd): &(u64, OverlayCommand), cx| {
                    app.control_dictation(*session, *cmd, cx)
                },
            )
            .detach();
            app.indicator = Some(signal.clone());
            let task = IndicatorView::open(signal, cx);
            cx.spawn(async move |this, cx| {
                if task.await.is_err() {
                    let _ = this.update(cx, |app, cx| app.fallback(status.session, cx));
                }
            })
            .detach();
        })
        .detach();
    }

    fn fallback(&mut self, session: u64, cx: &mut Context<Self>) {
        if self
            .dictation_indicator()
            .is_some_and(|s| s.session == session)
        {
            self.indicator = None;
            self.indicator_fallback = true;
            cx.notify();
        }
    }
}

struct IndicatorView {
    #[cfg(all(test, windows, feature = "gpu-probe"))]
    first: Option<resona_platform::probe::FirstPresentation>,
    state: Indicator,
    source: WeakEntity<Signal>,
    surface: Surface,
    motion: crate::motion::SurfaceMotion,
    presented: Option<Island>,
    progress: f32,
    glass: bool,
}

impl IndicatorView {
    fn open(signal: Entity<Signal>, cx: &mut App) -> Task<anyhow::Result<WindowHandle<Self>>> {
        let size = size(px(252.), px(72.));
        let area = cx
            .primary_display()
            .map(|d| d.visible_bounds())
            .unwrap_or_default();
        let bounds = Bounds::new(
            point(
                area.center().x - size.width / 2.,
                area.bottom() - size.height - px(8.),
            ),
            size,
        );
        let options = WindowOptions {
            inactive_frame_interval: crate::motion::INACTIVE_FRAME_INTERVAL,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_background: WindowBackgroundAppearance::Transparent,
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            show: false,
            is_minimizable: false,
            is_resizable: false,
            is_movable: false,
            ..Default::default()
        };
        let opening = cx.open_window(options, move |win, cx| {
            cx.new(|cx: &mut Context<Self>| {
                win.set_window_title("Resona · Dictation");
                let mut view = Self {
                    #[cfg(all(test, windows, feature = "gpu-probe"))]
                    first: None,
                    state: signal.read(cx).0,
                    source: signal.downgrade(),
                    surface: Surface::default(),
                    motion: Default::default(),
                    presented: None,
                    progress: 1.,
                    glass: false,
                };
                cx.observe_in(&signal, win, |view, signal, win, cx| {
                    let status = signal.read(cx).0;
                    let reposition = status.session != view.state.session;
                    if reposition {
                        view.motion = Default::default();
                    }
                    view.state = status;
                    if reposition {
                        view.configure(win, true, cx);
                    } else {
                        // Apply the new region with the matching frame, never at notification time.
                        view.progress = 0.;
                    }
                    cx.notify();
                })
                .detach();
                cx.observe_release_in(&signal, win, |_, _, win, _| win.remove_window())
                    .detach();
                cx.observe_window_display(win, |view, win, cx| view.configure(win, false, cx))
                    .detach();
                view.configure(win, true, cx);
                // The cursor may be on a different monitor than the library.
                // A synchronous WM_SIZE can arrive while GPUI is constructing the root.
                win.bounds_changed(cx);
                view
            })
        });
        cx.spawn(async move |cx| {
            let handle = opening.await?;
            handle.update(cx, |_view, win, _| -> anyhow::Result<()> {
                #[cfg(all(test, windows, feature = "gpu-probe"))]
                {
                    anyhow::ensure!(
                        win.viewport_size() == size,
                        "wrong initial indicator viewport {:?} at {}x",
                        win.viewport_size(),
                        win.scale_factor()
                    );
                    let frame = win.render_to_image()?;
                    eprintln!(
                        "indicator scale={} viewport={:?} target={}x{}",
                        win.scale_factor(),
                        win.viewport_size(),
                        frame.width(),
                        frame.height()
                    );
                    _view.first = Some(resona_platform::probe::verify_initial(
                        win,
                        frame.width(),
                        frame.as_raw(),
                        &[_view.panel()],
                    )?);
                }
                resona_platform::present_inactive(win)?;
                Ok(())
            })??;
            Ok(handle)
        })
    }

    fn configure(&mut self, win: &mut Window, position: bool, cx: &mut Context<Self>) {
        if self.apply(win, position, cx).is_err() {
            if let Some(source) = self.source.upgrade() {
                source.update(cx, |s, cx| cx.emit(OverlayFailure(s.0.session)));
            }
            win.remove_window();
        }
    }

    fn panel(&self) -> Island {
        self.presented
            .unwrap_or_else(|| self.state.frame(&mut Default::default()).0)
    }

    fn apply(&mut self, win: &mut Window, _position: bool, _cx: &App) -> std::io::Result<()> {
        #[cfg(windows)]
        if _position {
            #[cfg(not(all(test, feature = "gpu-probe")))]
            let display = None;
            #[cfg(all(test, feature = "gpu-probe"))]
            let display = render_test::target_display(_cx)?;
            self.surface.place_indicator(win, display)?;
        }
        let (panel, progress) = self.state.frame(&mut self.motion);
        self.progress = progress;
        self.glass = self.surface.apply(win, &[panel], self.state.glass)?;
        self.presented = Some(panel);
        Ok(())
    }

    fn dispatch(&self, cmd: OverlayCommand, cx: &mut Context<Self>) {
        if let Some(signal) = self.source.upgrade() {
            signal.update(cx, |_, cx| cx.emit((self.state.session, cmd)));
        }
    }
}

struct OverlayFailure(u64);
impl EventEmitter<OverlayFailure> for Signal {}

impl Render for IndicatorView {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.progress < 1. {
            self.configure(win, false, cx);
            if self.progress < 1. {
                win.request_animation_frame();
            }
        }
        let state = Indicator {
            glass: self.glass,
            ..self.state
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(crate::style::FONT)
            .child(state.capsule(
                self.panel(),
                self.progress,
                true,
                cx.listener(|view, _, _, cx| view.dispatch(OverlayCommand::Pause, cx)),
                cx.listener(|view, _, _, cx| view.dispatch(OverlayCommand::Stop, cx)),
            ))
    }
}
