use super::Panel;
use crate::motion::{POPUP_EPSILON, POPUP_SPRING};
use gpui::{prelude::*, *};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

const LIVE_LAYER: usize = 2;
const EXIT_LAYER: usize = 1;

pub(super) type ExitView = Box<dyn Fn() -> Stateful<Div>>;

/// Keep the entire rounded material under the options, including while
/// reversing. Fading the backdrop itself exposes sharp text behind the menu.
#[cfg(not(feature = "dock-filter"))]
pub(super) fn surface(mut list: Stateful<Div>, amount: f32) -> (Div, Stateful<Div>) {
    // Grow the material within the existing padding. The labels stay at
    // their measured size, so opening never reflows a long option.
    let mut material = div().absolute().inset(px(3. * (1. - amount)));
    material.style().background = list.style().background.take();
    material.style().corner_radii = list.style().corner_radii.clone();
    material.style().box_shadow = list.style().box_shadow.take();
    (
        div().relative().child(material),
        list.opacity(0.38 + 0.62 * amount),
    )
}

struct Exit {
    view: ExitView,
    placement: Bounds<Pixels>,
    scroll: Option<ScrollHandle>,
}

#[derive(Default)]
struct Scroll {
    handle: ScrollHandle,
    bar: crate::scrollbar::Scrollbar,
}

#[derive(Default)]
struct Windows(RefCell<HashMap<WindowId, HashMap<GlobalElementId, Presence>>>);

impl Global for Windows {}

#[cfg(not(feature = "dock-filter"))]
fn windows(cx: &mut App) -> &Windows {
    if !cx.has_global::<Windows>() {
        cx.on_window_closed(|cx, id| {
            if let Some(windows) = cx.try_global::<Windows>() {
                windows.0.borrow_mut().remove(&id);
            }
        })
        .detach();
        cx.set_global(Windows::default());
    }
    cx.global::<Windows>()
}

#[derive(Default)]
struct Presence {
    open: bool,
    seen: bool,
    spring: SpringState,
    updated_at: Option<Instant>,
    exit: Option<Rc<Exit>>,
}

impl Presence {
    fn sample(&mut self, open: bool, now: Instant, reduce_motion: bool) -> f32 {
        let target = if open { 1. } else { 0. };
        if let Some(previous) = self.updated_at.replace(now) {
            let previous_target = if self.open { 1. } else { 0. };
            self.spring = POPUP_SPRING.step(
                self.spring,
                previous_target,
                now.saturating_duration_since(previous).as_secs_f32(),
            );
        }
        self.open = open;
        if reduce_motion || POPUP_SPRING.is_settled(self.spring, target, POPUP_EPSILON) {
            self.spring = SpringState {
                position: target,
                velocity: 0.,
            };
        }
        self.spring.position.clamp(0., 1.)
    }

    fn animating(&self) -> bool {
        let target = if self.open { 1. } else { 0. };
        self.spring.velocity != 0. || self.spring.position != target
    }
}

pub(super) fn slot(id: ElementId, panel: Panel) -> Deferred {
    let panel = canvas(
        move |bounds, win, cx| {
            let key = win.with_global_id(id, |key, _| key.clone());
            let default = panel.scroll.is_none().then(|| {
                win.with_element_state(&key, |scroll: Option<Rc<Scroll>>, _| {
                    let scroll = scroll.unwrap_or_default();
                    (scroll.clone(), scroll)
                })
            });
            #[cfg(feature = "dock-filter")]
            {
                let (mut menu, placement) = panel.layout(
                    bounds,
                    1.,
                    win,
                    cx,
                    default.as_ref().map(|scroll| (&scroll.handle, &scroll.bar)),
                );
                menu.prepaint_at(placement.origin, win, cx);
                menu
            }
            #[cfg(not(feature = "dock-filter"))]
            {
                let mut panel = panel;
                let exit_view = panel.exit_view.take();
                let scroll = panel
                    .scroll
                    .take()
                    .or_else(|| default.as_ref().map(|scroll| scroll.handle.clone()));
                let now = Instant::now();
                let amount = {
                    let mut windows = windows(cx).0.borrow_mut();
                    let state = windows
                        .entry(win.window_handle().window_id())
                        .or_default()
                        .entry(key.clone())
                        .or_default();
                    state.seen = true;
                    let amount = state.sample(
                        true,
                        now,
                        resona_platform::preferences::current().reduce_motion,
                    );
                    if state.animating() {
                        win.request_animation_frame();
                    }
                    amount
                };
                let (mut menu, placement) = panel.layout(
                    bounds,
                    amount,
                    win,
                    cx,
                    default.as_ref().map(|scroll| (&scroll.handle, &scroll.bar)),
                );
                menu.prepaint_at(placement.origin, win, cx);
                {
                    let mut windows = windows(cx).0.borrow_mut();
                    let state = windows
                        .get_mut(&win.window_handle().window_id())
                        .and_then(|panels| panels.get_mut(&key))
                        .expect("live popup presence was registered");
                    state.exit = exit_view.map(|view| {
                        let scroll = scroll.map(|live| {
                            let frozen = ScrollHandle::new();
                            frozen.set_offset(live.offset());
                            frozen
                        });
                        Rc::new(Exit {
                            view,
                            placement,
                            scroll,
                        })
                    });
                }
                menu
            }
        },
        |_, mut menu, win, cx| menu.paint(win, cx),
    );
    deferred(panel.absolute().inset_0()).with_priority(LIVE_LAYER)
}

pub(super) fn exits() -> Deferred {
    let collect = canvas(
        |_, win, cx| {
            let Some(windows) = cx.try_global::<Windows>() else {
                return;
            };
            let now = Instant::now();
            let reduce = resona_platform::preferences::current().reduce_motion;
            let window = win.window_handle().window_id();
            let mut exiting = Vec::new();
            {
                let mut windows = windows.0.borrow_mut();
                let Some(panels) = windows.get_mut(&window) else {
                    return;
                };
                panels.retain(|_, state| {
                    if std::mem::take(&mut state.seen) {
                        return true;
                    }
                    let Some(exit) = &state.exit else {
                        return false;
                    };
                    let exit = exit.clone();
                    let amount = state.sample(false, now, reduce);
                    if !state.animating() && amount == 0. {
                        return false;
                    }
                    exiting.push((exit, amount));
                    true
                });
                if panels.is_empty() {
                    windows.remove(&window);
                }
            }
            if exiting.is_empty() {
                return;
            }
            // Collect after the live panels have marked themselves, then paint
            // exits below any newly opened panel.
            let mut layer = canvas(
                move |_, win, cx| {
                    exiting
                        .into_iter()
                        .enumerate()
                        .map(|(index, (exit, amount))| {
                            win.with_id(("panel-exit", index), |win| {
                                let area = exit.placement;
                                let list = (exit.view)()
                                    .w(area.size.width)
                                    .h(area.size.height)
                                    .overflow_hidden()
                                    .when_some(exit.scroll.as_ref(), |d, scroll| {
                                        d.track_scroll(scroll)
                                    });
                                #[cfg(not(feature = "dock-filter"))]
                                let (frame, list) = surface(list, amount);
                                #[cfg(feature = "dock-filter")]
                                let (frame, list) = (div(), list.opacity(amount));
                                let mut menu = frame.child(list).into_any_element();
                                menu.layout_as_root(
                                    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                                    win,
                                    cx,
                                );
                                win.with_content_mask(Some(ContentMask::default()), |win| {
                                    menu.prepaint_at(exit.placement.origin, win, cx);
                                });
                                menu
                            })
                        })
                        .collect::<Vec<_>>()
                },
                |_, menus, win, cx| {
                    for (index, mut menu) in menus.into_iter().enumerate() {
                        win.with_id(("panel-exit", index), |win| {
                            menu.paint(win, cx);
                        });
                    }
                },
            )
            .into_any_element();
            layer.layout_as_root(AvailableSpace::min_size(), win, cx);
            win.defer_draw(layer, Point::default(), EXIT_LAYER, None);
            win.request_animation_frame();
        },
        |_, (), _, _| {},
    );
    // GPUI prepaints deferred children in the following round. Give a menu
    // inside another menu the same chance to register as a root popup.
    let collect_nested = canvas(
        move |_, win, cx| {
            let mut collect = collect.into_any_element();
            collect.layout_as_root(AvailableSpace::min_size(), win, cx);
            win.defer_draw(collect, Point::default(), LIVE_LAYER + 1, None);
        },
        |_, (), _, _| {},
    );
    deferred(collect_nested.absolute().inset_0()).with_priority(LIVE_LAYER + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[::core::prelude::v1::test]
    fn reopening_a_closing_menu_preserves_the_rendered_position() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut menu = Presence::default();
        assert_eq!(menu.sample(true, start, false), 0.);
        assert!(menu.animating());
        let opening = menu.sample(true, at(32), false);
        assert!(opening > 0. && opening < 1.);
        assert_eq!(menu.sample(true, at(240), false), 1.);
        assert_eq!(menu.sample(false, at(240), false), 1.);
        let closing = menu.sample(false, at(288), false);
        assert!(closing > 0. && closing < 1.);
        assert_eq!(menu.sample(true, at(288), false), closing);
        assert_eq!(menu.sample(true, at(550), false), 1.);
        assert!(!menu.animating());
        assert_eq!(menu.sample(false, at(551), true), 0.);
        assert_eq!(menu.sample(true, at(552), true), 1.);
        assert!(!menu.animating());
    }
}
