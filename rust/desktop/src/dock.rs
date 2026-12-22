use crate::{Resona, style::icon};
use gpui::{prelude::*, *};

pub const CLOSED_HEIGHT: f32 = 42. + 44.;

const INSET: f32 = 16.;
const GAP: f32 = 8.;
// Match the five fixed targets, gaps and padding in Resona::graph_actions.
pub(crate) const GRAPH_TOOLS_WIDTH: f32 = 196.;
const MIN_GRAPH_COMPOSER_WIDTH: f32 = 242.;

struct DockWidths {
    closed: Pixels,
    composer: Pixels,
    inset: Pixels,
    stack_graph_tools: bool,
}

impl DockWidths {
    fn new(width: Pixels, graph_tools: bool, assistant: bool, openness: f32) -> Self {
        let available = (width - px(2. * INSET)).max(px(0.));
        let graph_space = px(GRAPH_TOOLS_WIDTH + GAP);
        // Choose the row from the viewport, so changing mode or reversing an
        // opening transition cannot cause the graph controls to jump rows.
        let stack_graph_tools =
            graph_tools && available < graph_space + px(MIN_GRAPH_COMPOSER_WIDTH);
        let inline_graph_space = if graph_tools && !stack_graph_tools {
            graph_space
        } else {
            px(0.)
        };
        let room = available - inline_graph_space;
        let closed = room.min(px(if assistant { 332. } else { 284. }));
        let open = room.min(px(560.));
        let composer = closed + (open - closed) * openness;
        let group = if stack_graph_tools {
            composer.max(px(GRAPH_TOOLS_WIDTH))
        } else {
            composer + inline_graph_space
        };
        let inset = if graph_tools {
            ((width - group) * 0.5).max(px(INSET))
        } else {
            px(INSET)
        };
        Self {
            closed,
            composer,
            inset,
            stack_graph_tools,
        }
    }
}

pub fn query_height(height: Pixels) -> Pixels {
    (height * 0.24).min(px(142.))
}

// Distance from the measured top of the dock and remaining content opacity.
// Keep in sync with ui/scroll-edges.css and ui/dock-blur.ts.
const EDGE: [(f32, f32); 6] = [
    (6., 1.),
    (14., 0.96),
    (25., 0.75),
    (40., 0.35),
    (54., 0.08),
    (62., 0.),
];
pub const END: f32 = EDGE[EDGE.len() - 1].0;

#[cfg(feature = "dock-filter")]
pub fn dock_filter(tint: Hsla, clearance: Pixels) -> impl IntoElement {
    // The staged renderer recognizes this borderless dashed gradient and
    // filters a copy of the list before drawing the controls on top.
    canvas(
        |_, _, _| (),
        move |bounds, _, win, _| {
            win.paint_quad(quad(
                bounds,
                px(0.),
                linear_gradient(
                    180.,
                    linear_color_stop(tint.opacity(0.), 0.),
                    linear_color_stop(tint, 1.),
                ),
                px(0.),
                tint,
                BorderStyle::Dashed,
            ));
        },
    )
    .absolute()
    .left_0()
    .right_0()
    .bottom(clearance - px(END))
    .h(px(END - EDGE[0].0))
}

impl Resona {
    #[cfg(feature = "dock-filter")]
    pub fn dock_edge(&self) -> impl IntoElement {
        dock_filter(self.library_tint(), self.dock_clearance)
    }

    #[cfg(not(feature = "dock-filter"))]
    pub fn dock_edge(&self) -> impl IntoElement {
        let tint = self.palette.bg;
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(self.dock_clearance - px(END))
            .flex()
            .flex_col()
            .children(EDGE.windows(2).map(move |pair| {
                let [(start, a), (end, b)] = [pair[0], pair[1]];
                div().h(px(end - start)).bg(linear_gradient(
                    180.,
                    linear_color_stop(tint.opacity(1. - a), 0.),
                    linear_color_stop(tint.opacity(1. - b), 1.),
                ))
            }))
    }

    pub fn dock(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let enabled = self.chat_available();
        let chat = enabled && self.chat.active;
        let expanded = self.search_open;
        let review = self.review_actions(cx);
        let graph = self.graph_actions(cx);
        let graph_tools = graph.is_some();
        let widths = DockWidths::new(width, graph_tools, enabled, self.motion.openness);
        let title = if chat {
            l.t("Вопрос ассистенту", "Ask assistant")
        } else {
            l.t("Поиск по библиотеке", "Search library")
        };
        let placeholder = if chat && graph_tools && widths.closed < px(272.) {
            l.t(title, "Ask… @ to choose")
        } else if chat {
            l.t("Спросить… @ для выбора", "Ask… @ to choose")
        } else if enabled {
            l.t("Найти в библиотеке…", "Find in library…")
        } else {
            title
        };
        let show_shortcut = if graph_tools {
            // Leave room for the longer Russian prompt and the Windows badge.
            widths.closed >= px(if enabled { 320. } else { 250. })
        } else {
            (review.is_none() || width >= px(620.)) && (!enabled || width >= px(360.))
        };
        let dismiss_on_outside = expanded
            && !self.chat_recipe_open()
            && !self.chat_sources_open()
            && !self.objects.graph_options_open();
        let dismiss = || {
            cx.listener(|app, _, _, cx| {
                app.search_open = false;
                cx.notify();
            })
        };
        let app = cx.weak_entity();
        let previous = self.dock_clearance;
        #[cfg(test)]
        let record_bar = self.appearance.bounds_recorder("composer");
        let dock = div()
            .absolute()
            .bottom(px(if self.profile.size.height <= px(490.) {
                38.
            } else {
                42.
            }))
            .left(widths.inset)
            .right(widths.inset)
            .flex()
            .gap(px(GAP))
            .items_end()
            .justify_center()
            .when(widths.stack_graph_tools, |d| d.flex_col().items_center())
            .when(!graph_tools && width < px(490.), |d| d.flex_wrap())
            // Keep the composer open while using the graph toolbar or its menu.
            .when(graph_tools, |d| d.track_focus(&self.dock_focus))
            .when(graph_tools && dismiss_on_outside, |d| {
                d.on_mouse_down_out(dismiss())
            });
        // Results and chat float above the input. Anchor the edge mask to
        // the input itself, including extra lines and any wrapped actions.
        let bar = div()
            .when(!graph_tools, |d| d.track_focus(&self.dock_focus))
            .w(widths.composer)
            .min_w_0()
            .when(graph_tools, |d| d.flex_none())
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_children_prepainted(move |children, win, cx| {
                #[cfg(test)]
                record_bar(&children);
                let Some(top) = children.last().map(|b| b.top()) else {
                    return;
                };
                let height = win.viewport_size().height - top;
                if height != previous {
                    let app = app.clone();
                    cx.defer(move |cx| {
                        let _ = app.update(cx, |app, cx| {
                            if app.dock_clearance != height {
                                app.dock_clearance = height;
                                cx.notify();
                            }
                        });
                    });
                }
            });
        let tokens = (chat && expanded)
            .then(|| self.mention_tokens(cx))
            .flatten();
        let with_tokens = tokens.is_some();
        let composer = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(if with_tokens { 20. } else { 22. }))
            .bg(if self.graph_active() {
                p.graph_surface()
            } else {
                p.card
            })
            .shadow(if with_tokens {
                p.floating_shadow()
            } else {
                p.dock_shadow()
            })
            .occlude()
            .children(tokens);
        let row = div()
            .flex()
            .w_full()
            .when(!expanded, |el| el.items_center().h(px(44.)))
            .when(expanded, |el| {
                el.items_end()
                    .min_h(px(44.))
                    .py(px(if enabled { 4. } else { 6. }))
            })
            .gap(px(8.))
            .pl(px(if enabled { 4. } else { 14. }))
            .pr(px(if expanded { 6. } else { 12. }))
            .when(with_tokens, |el| el.p(px(10.)))
            .when(enabled, |el| el.child(self.mode_buttons(cx)))
            .when(!enabled, |el| {
                el.child(
                    icon(include_bytes!("../art/Search.svg"), 18.)
                        .text_color(p.muted)
                        .flex_none()
                        .when(expanded, |s| s.mb(px(7.))),
                )
            });
        if !expanded {
            let activate = p
                .control("search", title)
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_between()
                .text_size(px(14.))
                .text_color(p.muted)
                .child(div().min_w_0().truncate().child(placeholder))
                .when(show_shortcut, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .text_size(px(12.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::MEDIUM)
                            .rounded(px(6.))
                            .bg(p.active)
                            .child(if cfg!(windows) { "Ctrl K" } else { "⌘ K" }),
                    )
                })
                .on_click(cx.listener(move |app, _, win, cx| {
                    if chat {
                        app.search_open = true;
                        app.chat.field.focus_handle(cx).focus(win, cx);
                        cx.notify();
                    } else {
                        app.open_search(win, cx)
                    }
                }));
            return dock
                .child(bar.child(composer.child(row.child(activate))))
                .children(graph)
                .children(review);
        }
        let height = self.profile.size.height;
        let query_height = query_height(height);
        let tools_below = if widths.stack_graph_tools {
            44. + GAP
        } else {
            0.
        };
        let max_height = px(440.)
            .min(height * 0.6)
            .min(height - query_height - px(114. + tools_below));
        let bar = bar
            .when(!chat, |el| {
                el.capture_key_down(cx.listener(Self::suggestion_key))
                    .children(self.suggestions(max_height, cx).map(|contents| {
                        // The list floats above sharp rows. Fade its contents, but keep
                        // the material at full strength whenever the popup is visible.
                        let popup = move |contents: Div, time: f32| {
                            let ease = |t| crate::motion::easing(t, 0.22, 0.8, 0.26);
                            div()
                                .relative()
                                .w_full()
                                .top(px(4. * (1. - ease(time))))
                                .rounded(px(18.))
                                .occlude()
                                .when(time > 0., |el| el.bg(p.card).shadow(p.floating_shadow()))
                                .child(contents.opacity(ease(time * (160. / 140.))))
                        };
                        if resona_platform::preferences::current().reduce_motion {
                            return popup(contents, 1.).into_any_element();
                        }
                        contents
                            .with_animation(
                                "show-search-popup",
                                Animation::new(std::time::Duration::from_millis(160)),
                                popup,
                            )
                            .into_any_element()
                    }))
            })
            .when(chat, |el| el.child(self.chat_log(cx)))
            .child(
                composer.child(
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(5.))
                            .when(enabled, |d| d.my(px(2.)))
                            .line_height(px(22.))
                            .when(chat, |el| {
                                el.capture_key_down(cx.listener(Self::mention_key))
                            })
                            .child(if chat {
                                self.chat.field.clone()
                            } else {
                                self.search.clone()
                            }),
                    )
                    .when(chat, |el| {
                        el.child(
                            div()
                                .group("assistant-actions")
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(4.))
                                .mb(px(2.))
                                .children(self.chat_recipe_button(cx))
                                .child(self.send_button(cx)),
                        )
                    })
                    .when(!chat, |el| {
                        el.child(
                            p.button("dismiss", l.t("Закрыть", "Close"))
                                .size(px(32.))
                                .rounded_full()
                                .when(enabled, |d| d.mb(px(2.)))
                                .child(
                                    icon(include_bytes!("../art/X.svg"), 16.).text_color(p.muted),
                                )
                                .on_click(cx.listener(|app, _, win, cx| {
                                    app.search_open = false;
                                    app.focus.focus(win, cx);
                                    cx.notify();
                                })),
                        )
                    }),
                ),
            )
            .when(!graph_tools && dismiss_on_outside, |bar| {
                bar.on_mouse_down_out(dismiss())
            });
        dock.child(bar).children(graph).children(review)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn graph_composer_and_tools_fit_on_one_row_at_supported_widths() {
        // A 1030px window can have a 216px docked sidebar or a collapsed one.
        let cases: [(f32, f32, f32); 5] = [
            (480., 244., 244.),
            (560., 324., 324.),
            (780., 332., 544.),
            (814., 332., 560.),
            (1030., 332., 560.),
        ];
        for (page, closed, open) in cases {
            for assistant in [false, true] {
                let expected_closed = px(if assistant { closed } else { closed.min(284.) });
                let resting = DockWidths::new(px(page), true, assistant, 0.);
                let expanded = DockWidths::new(px(page), true, assistant, 1.);
                assert_eq!(resting.composer, expected_closed);
                assert_eq!(expanded.composer, px(open));
                for frame in [resting, expanded] {
                    assert!(!frame.stack_graph_tools);
                    assert!(frame.inset >= px(INSET));
                    assert_eq!(
                        frame.inset * 2. + frame.composer + px(GRAPH_TOOLS_WIDTH + GAP),
                        px(page),
                    );
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn graph_layout_keeps_room_for_tools_during_sidebar_and_composer_motion() {
        // Sidebar motion can pass through widths smaller than the drawer breakpoint.
        for page in [565., 620., 700., 779., 814.] {
            let mut last = px(0.);
            for step in 0..=16 {
                let frame = DockWidths::new(px(page), true, true, step as f32 / 16.);
                assert!(!frame.stack_graph_tools);
                assert!(frame.composer >= last);
                assert!(frame.composer + px(GRAPH_TOOLS_WIDTH + GAP + 2. * INSET) <= px(page));
                last = frame.composer;
            }
        }
    }

    #[::core::prelude::v1::test]
    fn narrow_graph_layout_wraps_only_below_the_required_width() {
        for progress in [0., 0.5, 1.] {
            let stacked = DockWidths::new(px(477.), true, true, progress);
            let inline = DockWidths::new(px(478.), true, true, progress);
            assert!(stacked.stack_graph_tools);
            assert!(!inline.stack_graph_tools);
            assert!(stacked.composer <= px(477. - 2. * INSET));
            assert_eq!(inline.composer, px(MIN_GRAPH_COMPOSER_WIDTH));
        }
    }
}
