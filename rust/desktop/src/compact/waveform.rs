use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

const TRANSITION: Duration = Duration::from_millis(110);
const RECORDING_BASELINE: f32 = 2.;

struct Motion<const N: usize> {
    from: [f32; N],
    target: [f32; N],
    started: Option<Instant>,
}

impl<const N: usize> Motion<N> {
    fn new(levels: [f32; N]) -> Self {
        Self {
            from: levels,
            target: levels,
            started: None,
        }
    }

    fn levels(&self, now: Instant) -> [f32; N] {
        let Some(started) = self.started else {
            return self.target;
        };
        let t = (now.duration_since(started).as_secs_f32() / TRANSITION.as_secs_f32()).min(1.);
        let t = crate::motion::easing(t, 0., 0., 0.58);
        std::array::from_fn(|i| self.from[i] + (self.target[i] - self.from[i]) * t)
    }

    fn update(&mut self, next: [f32; N], now: Instant, reduce_motion: bool) -> ([f32; N], bool) {
        if reduce_motion {
            *self = Self::new(next);
            return (next, false);
        }
        if next != self.target {
            self.from = self.levels(now);
            self.target = next;
            self.started = Some(now);
        } else if self
            .started
            .is_some_and(|start| now.duration_since(start) >= TRANSITION)
        {
            self.started = None;
        }
        (self.levels(now), self.started.is_some())
    }
}

struct Track {
    count: usize,
    left: f32,
    width: f32,
    pitch: f32,
    span: f32,
}

impl Track {
    fn new(bounds: Bounds<Pixels>, scale: f32, available: usize, trailing: bool) -> Self {
        // Keep the cadence uniform even at fractional display scaling.
        let left = (f32::from(bounds.left()) * scale).ceil();
        let right = (f32::from(bounds.right()) * scale).floor();
        let bar = (2. * scale).round();
        let pitch = (4. * scale).round();
        let count = (((right - left + pitch - bar) / pitch).floor() as usize).min(available);
        // Add or remove a pair on a centered track. Keeping the same parity
        // also preserves the identity of every bar that remains visible.
        let count = if !trailing && count % 2 != available % 2 {
            count.saturating_sub(1)
        } else {
            count
        };
        let span = count.saturating_sub(1) as f32 * pitch + bar;
        let origin = if trailing {
            right - span
        } else {
            left + ((right - left - span) / 2.).floor()
        };
        Self {
            count,
            left: origin / scale,
            width: bar / scale,
            pitch: pitch / scale,
            span: span / scale,
        }
    }

    fn fill(&self, index: usize, color: Hsla) -> Background {
        let x = index as f32 * self.pitch;
        let alpha = |x: f32| (x.min(self.span - x) / (self.span * 0.14)).clamp(0., 1.);
        let start = alpha(x);
        let end = alpha(x + self.width);
        if self.count == 1 || (start == 1. && end == 1.) {
            return color.into();
        }
        linear_gradient(
            90.,
            linear_color_stop(color.opacity(start), 0.),
            linear_color_stop(color.opacity(end), 1.),
        )
    }
}

fn paint_bar(win: &mut Window, bar: Bounds<Pixels>, cap_height: Pixels, color: Background) {
    // Quads snap both vertical edges. Retain the interpolated subpixel
    // height by drawing the same shape as a filled path.
    let mid = bar.center().x;
    let radii = point(bar.size.width / 2., cap_height);
    let bottom = bar.bottom();
    let top = bar.top();
    let mut path = PathBuilder::fill();
    path.move_to(point(bar.left(), top + cap_height));
    path.arc_to(radii, px(0.), false, true, point(mid, top));
    path.arc_to(
        radii,
        px(0.),
        false,
        true,
        point(bar.right(), top + cap_height),
    );
    path.line_to(point(bar.right(), bottom - cap_height));
    path.arc_to(radii, px(0.), false, true, point(mid, bottom));
    path.arc_to(
        radii,
        px(0.),
        false,
        true,
        point(bar.left(), bottom - cap_height),
    );
    path.close();
    if let Ok(path) = path.build() {
        win.paint_path(path, color);
    }
}

#[derive(IntoElement)]
struct Waveform<const N: usize> {
    id: ElementId,
    levels: [f32; N],
    color: Hsla,
    height: f32,
    trailing: bool,
    opacity: f32,
}

impl<const N: usize> RenderOnce for Waveform<N> {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let reduce_motion = resona_platform::preferences::current().reduce_motion;
        #[cfg(all(test, windows, feature = "gpu-probe"))]
        let (now, reduce_motion) = cx
            .try_global::<pixels::Clock>()
            .map_or((now, reduce_motion), |clock| (clock.0, clock.1));
        let motion = win.use_keyed_state(self.id, cx, |_, _| {
            (Motion::new(self.levels), Motion::new([self.opacity]))
        });
        let (levels, opacity, active) = motion.update(cx, |(height, opacity), _| {
            let (levels, changing_height) = height.update(self.levels, now, reduce_motion);
            let ([alpha], changing_alpha) = opacity.update([self.opacity], now, reduce_motion);
            (levels, alpha, changing_height || changing_alpha)
        });
        if active {
            win.request_animation_frame();
        }
        canvas(
            |_, _, _| (),
            move |bounds, _, win, _| {
                let scale = win.scale_factor();
                let track = Track::new(bounds, scale, N, self.trailing);
                let first = if self.trailing {
                    N - track.count
                } else {
                    (N - track.count) / 2
                };
                let center = bounds.center().y;
                let color = self.color.opacity(opacity);
                for (i, &height) in levels[first..first + track.count].iter().enumerate() {
                    let left = px(track.left + i as f32 * track.pitch);
                    let fill = track.fill(i, color);
                    if self.trailing && height == RECORDING_BASELINE {
                        // Silence is a dot on the same grid as an active bar.
                        // Give it whole pixel rows so subpixel path coverage
                        // cannot erase a complete quiet track.
                        let rows = (RECORDING_BASELINE * scale).floor().max(1.);
                        let top = (f32::from(center) * scale - rows / 2.).round() / scale;
                        let bounds = Bounds::new(
                            point(left, px(top)),
                            size(px(track.width), px(rows / scale)),
                        );
                        win.paint_quad(
                            gpui::fill(bounds, fill).corner_radii(bounds.size.height / 2.),
                        );
                        continue;
                    }
                    let bar = Bounds::new(
                        point(left, center - px(height / 2.)),
                        size(px(track.width), px(height)),
                    );
                    let cap_height = if self.trailing {
                        track.width.min(height) / 2.
                    } else {
                        // The dictation indicator scales the 0.35 px cap with its height.
                        height * 0.175
                    };
                    paint_bar(win, bar, px(cap_height), fill);
                }
            },
        )
        .min_w_0()
        .when(self.trailing, |el| el.w_full().flex_none())
        .when(!self.trailing, |el| el.flex_1())
        .h(px(self.height))
    }
}

pub(super) fn recording<const N: usize>(
    id: impl Into<ElementId>,
    levels: [f32; N],
    color: Hsla,
) -> impl IntoElement {
    Waveform {
        id: id.into(),
        levels: levels.map(|v| RECORDING_BASELINE + v * 8.),
        color,
        height: 10.,
        trailing: true,
        opacity: 1.,
    }
}

pub(crate) fn dictation(
    id: impl Into<ElementId>,
    levels: [u8; 17],
    color: Hsla,
    paused: bool,
) -> impl IntoElement {
    Waveform {
        id: id.into(),
        levels: levels.map(|v| (2. * f32::from(v)).clamp(2., 24.)),
        color,
        height: 24.,
        trailing: false,
        opacity: if paused { 0.48 } else { 1. },
    }
}

#[cfg(all(test, windows, feature = "gpu-probe"))]
mod pixels {
    use super::*;
    use anyhow::{Context as _, Result, ensure};
    use image::RgbaImage;
    use std::{cell::RefCell, path::PathBuf, rc::Rc};

    pub(super) struct Clock(pub Instant, pub bool);
    impl Global for Clock {}

    #[derive(Clone, Copy, Default)]
    struct Host {
        dark: bool,
        loud: bool,
        paused: bool,
        narrow: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let p = crate::style::Palette::new(self.dark);
            let shrink = if self.narrow { 16. } else { 0. };
            div()
                .size_full()
                .bg(p.bg)
                .child(
                    div()
                        .absolute()
                        .top(px(6.25))
                        .left(px(8.25 + shrink))
                        .w(px(100. - shrink))
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .bg(p.panel)
                        .child(recording(
                            "recorder",
                            [if self.loud { 1. } else { 0. }; 52],
                            p.accent,
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(34.25))
                        .left(px(23.25 + shrink / 2.))
                        .w(px(70. - shrink))
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .bg(rgb(0x19191c))
                        .child(dictation(
                            "dictation",
                            [if self.loud { 10 } else { 1 }; 17],
                            white(),
                            self.paused,
                        )),
                )
        }
    }

    #[::core::prelude::v1::test]
    #[ignore = "uses a hidden D3D11 surface and a simulated GPUI display scale"]
    fn hidden_waveform_frames() -> Result<()> {
        let output = std::env::var_os("RESONA_PROBE_OUTPUT").map(PathBuf::from);
        if let Some(dir) = &output {
            std::fs::create_dir_all(dir)?;
        }
        let result = Rc::new(RefCell::new(None));
        let out = result.clone();
        gpui_platform::application()
            .with_quit_mode(QuitMode::Explicit)
            .run(move |cx| {
                let open = cx.open_window(
                    WindowOptions {
                        show: false,
                        focus: false,
                        titlebar: None,
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(300.), px(180.)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| Host::default()),
                );
                cx.spawn(async move |cx| {
                    let outcome = async {
                        let window: AnyWindowHandle = open.await?.into();
                        let check = window.update(cx, |root, win, cx| {
                            ensure!(!resona_platform::visible(win), "waveform host was shown");
                            let root = root
                                .downcast::<Host>()
                                .ok()
                                .context("missing waveform host")?;
                            for scale in [1.25, 1.5, 1.75, 2.] {
                                win.set_scale_factor(scale);
                                for dark in [false, true] {
                                    check_frames(&root, win, cx, scale, dark, output.as_ref())
                                        .with_context(|| format!("scale={scale}, dark={dark}"))?;
                                }
                            }
                            Ok(())
                        });
                        window.update(cx, |_, win, _| win.remove_window())?;
                        check?
                    }
                    .await;
                    *out.borrow_mut() = Some(outcome);
                    let _ = cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result.take().context("missing waveform frames")?
    }

    fn check_frames(
        root: &Entity<Host>,
        win: &mut Window,
        cx: &mut App,
        scale: f32,
        dark: bool,
        output: Option<&PathBuf>,
    ) -> Result<()> {
        let start = Instant::now();
        let capture = |root: &Entity<Host>,
                       win: &mut Window,
                       cx: &mut App,
                       ms: u64,
                       state: Host,
                       reduce: bool| {
            cx.set_global(Clock(start + Duration::from_millis(ms), reduce));
            root.update(cx, |root, cx| {
                *root = state;
                cx.notify();
            });
            win.draw(cx).clear(cx);
            win.render_to_image()
        };
        let quiet = Host {
            dark,
            ..Host::default()
        };
        let loud = Host {
            loud: true,
            ..quiet
        };
        let paused = Host {
            paused: true,
            ..loud
        };
        let idle = capture(root, win, cx, 0, quiet, true)?;
        let onset = capture(root, win, cx, 0, loud, false)?;
        let middle = capture(root, win, cx, 35, loud, false)?;
        let pause = capture(root, win, cx, 35, paused, false)?;
        let fading = capture(root, win, cx, 80, paused, false)?;
        let settled = capture(root, win, cx, 150, paused, false)?;
        let reduced = capture(root, win, cx, 150, loud, true)?;
        let narrow = capture(
            root,
            win,
            cx,
            160,
            Host {
                narrow: true,
                ..loud
            },
            true,
        )?;
        ensure!(idle == onset, "the first audio packet jumped");
        ensure!(middle == pause, "pause interrupted the painted frame");
        ensure!(
            reduced.width() >= (110. * scale) as u32 && reduced.height() >= (67. * scale) as u32
        );
        let px_at = |x: f32| (x * scale).floor() as u32;
        let band_energy = |im: &RgbaImage, sample: f32, top: f32, bottom: f32, background: f32| {
            (px_at(top)..px_at(bottom))
                .map(|y| contrast(im, px_at(sample), y, px_at(background)))
                .sum::<u32>()
        };
        let column = |im: &RgbaImage, y: f32, bg: f32| {
            let mut runs: Vec<(u32, u32, u32)> = Vec::new();
            for x in 0..px_at(110.) {
                let delta = contrast(im, x, px_at(y), px_at(bg));
                if delta <= 2 {
                    continue;
                }
                if let Some(last) = runs.last_mut().filter(|last| last.1 == x) {
                    last.1 += 1;
                    last.2 += delta;
                } else {
                    runs.push((x, x + 1, delta));
                }
            }
            runs
        };
        for (center, background, trailing) in [(15.25, 8., true), (50.25, 36., false)] {
            let bars = column(&reduced, center, background);
            let small = column(&narrow, center, background);
            if trailing {
                let center_y = px_at(center);
                for &(left, right, _) in &bars[bars.len() / 4..bars.len() * 3 / 4] {
                    ensure!(
                        contrast(&idle, (left + right) / 2, center_y, px_at(background)) > 2,
                        "a silent bar disappeared from the active track"
                    );
                }
            }
            ensure!(
                !small.is_empty() && small.len() < bars.len(),
                "resize did not crop bars"
            );
            let width = (2. * scale).round() as u32;
            let pitch = (4. * scale).round() as u32;
            ensure!(bars.iter().all(|&(left, right, _)| right - left == width));
            ensure!(bars.windows(2).all(|pair| pair[1].0 - pair[0].0 == pitch));
            ensure!(bars[0].2 < bars[1].2 && bars[1].2 < bars[bars.len() / 2].2);
            ensure!(bars[0].2.abs_diff(bars[bars.len() - 1].2) <= width * 3);
            let offset = if trailing {
                bars.len() - small.len()
            } else {
                (bars.len() - small.len()) / 2
            };
            ensure!(small.iter().zip(&bars[offset..]).all(|(a, b)| a.0 == b.0));

            let (left, _, _) = bars[bars.len() / 2];
            let at = left as f32 / scale + 0.5;
            let energy = |im| band_energy(im, at, center - 11., center + 11., background);
            ensure!(energy(&onset) < energy(&middle) && energy(&middle) < energy(&reduced));
            if !trailing {
                let ink = |im| contrast(im, left + width / 2, px_at(center), px_at(background));
                ensure!(ink(&pause) > ink(&fading) && ink(&fading) > ink(&settled));
                ensure!(
                    ink(&reduced).abs_diff(ink(&pause)) <= 2,
                    "resume did not restore full ink"
                );
            }
        }
        if let Some(dir) = output {
            for (name, image) in [
                ("idle", idle),
                ("first", onset),
                ("middle", middle),
                ("paused", settled),
                ("resumed", reduced),
                ("narrow", narrow),
            ] {
                image.save(dir.join(format!(
                    "waveform-{}-{dark}-{name}.png",
                    (scale * 100.) as u32
                )))?;
            }
        }
        Ok(())
    }

    fn contrast(im: &RgbaImage, x: u32, y: u32, background: u32) -> u32 {
        im.get_pixel(x, y)
            .0
            .iter()
            .zip(im.get_pixel(x, background).0)
            .take(3)
            .map(|(&paint, base)| u32::from(paint.abs_diff(base)))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::{Motion, TRANSITION, Track};
    use gpui::{Bounds, point, px, size};
    use std::time::{Duration, Instant};

    #[test]
    fn wave_retargets_from_current_height_between_audio_packets() {
        let start = Instant::now();
        let mut motion = Motion::new([2.]);
        assert_eq!(motion.update([10.], start, false), ([2.], true));
        let middle = start + Duration::from_millis(45);
        let [height] = motion.levels(middle);
        assert!(height > 2. && height < 10.);
        assert_eq!(motion.update([4.], middle, false), ([height], true));
        assert_eq!(
            motion.update([4.], middle + TRANSITION, false),
            ([4.], false)
        );
        assert_eq!(
            motion.update([7.], middle + TRANSITION, true),
            ([7.], false)
        );
    }

    #[test]
    fn narrow_recording_track_crops_bars_without_changing_their_pitch() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let track = |x, w| {
                Track::new(
                    Bounds::new(point(px(x), px(6.25)), size(px(w), px(10.))),
                    scale,
                    52,
                    true,
                )
            };
            let wide = track(8.25, 100.);
            let narrow = track(94.25, 14.);
            assert!(narrow.count >= 3 && narrow.count < wide.count);
            assert_eq!(narrow.width, wide.width);
            assert_eq!(narrow.pitch, wide.pitch);
            let wide_last = wide.left + (wide.count - 1) as f32 * wide.pitch;
            let narrow_last = narrow.left + (narrow.count - 1) as f32 * narrow.pitch;
            assert!((wide_last - narrow_last).abs() < 0.001);
        }
    }
}
