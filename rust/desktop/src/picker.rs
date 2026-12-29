use crate::{
    Resona,
    settings::ACTION_HEIGHT,
    style::{Palette, icon},
};
use gpui::{prelude::*, *};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod motion;

pub(crate) const OPTION_GAP: f32 = 2.;

/// Keep the gap on the list so the first and last rows retain the panel inset.
pub(crate) fn option_list() -> Div {
    div().flex().flex_col().gap(px(OPTION_GAP))
}

pub(crate) fn chevron(open: bool, ink: Hsla) -> AnyElement {
    let glyph = icon(include_bytes!("../art/ChevronDown.svg"), 14.).text_color(ink);
    let target = if open { -1_f32 } else { 1. };
    let morph = |glyph: Svg, y| glyph.with_transformation(Transformation::scale(size(1., y)));
    if resona_platform::preferences::current().reduce_motion {
        return morph(glyph, target).into_any_element();
    }
    glyph
        .with_spring(
            "picker-chevron",
            SpringAnimation::new(crate::motion::POPUP_SPRING)
                .to(target)
                .with_epsilon(crate::motion::POPUP_EPSILON),
            morph,
        )
        .into_any_element()
}

#[derive(Default)]
pub(crate) struct Cursor {
    pub index: usize,
    pub scroll: ScrollHandle,
    pub indicator: crate::scrollbar::Scrollbar,
    prefix: String,
    last: Option<Instant>,
}

pub(crate) enum Intent {
    Preview,
    Choose(usize),
    Close,
    Tab,
    Ignore,
}

impl Cursor {
    pub fn reset(&mut self, index: usize) {
        self.index = index;
        self.scroll = ScrollHandle::new();
        self.indicator = Default::default();
        self.prefix.clear();
        self.last = None;
    }

    pub fn panel(&self, options: Stateful<Div>, ink: Hsla) -> Panel {
        Panel::new(options).track(&self.scroll, &self.indicator, ink)
    }

    /// Browsing a list must never change the form until the choice is confirmed.
    pub fn key(
        &mut self,
        event: &KeyDownEvent,
        labels: &[impl std::ops::Deref<Target = str>],
        selected: usize,
        open: bool,
    ) -> Intent {
        let key = &event.keystroke;
        if key.modifiers.alt || key.modifiers.control || key.modifiers.platform || labels.is_empty()
        {
            return Intent::Ignore;
        }
        let last = labels.len() - 1;
        if !open {
            self.reset(selected.min(last));
        }
        self.index = self.index.min(last);
        match key.key.as_str() {
            "escape" if open => return Intent::Close,
            "tab" if open => return Intent::Tab,
            "enter" | "space" if open => return Intent::Choose(self.index),
            "up" | "down" | "home" | "end" | "enter" | "space" if !open => {}
            "down" => self.index = (self.index + 1).min(last),
            "up" => self.index = self.index.saturating_sub(1),
            "home" => self.index = 0,
            "end" => self.index = last,
            text if text.chars().count() == 1 => {
                let now = Instant::now();
                if self
                    .last
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(550))
                {
                    self.prefix.clear();
                }
                self.last = Some(now);
                let text = text.to_lowercase();
                if self.prefix != text {
                    self.prefix.push_str(&text);
                }
                let Some(index) = labels
                    .iter()
                    .position(|label| label.to_lowercase().starts_with(&self.prefix))
                else {
                    return Intent::Ignore;
                };
                self.index = index;
            }
            _ => return Intent::Ignore,
        }
        Intent::Preview
    }
}

#[derive(Clone, Copy)]
pub(crate) enum SelectFace {
    Text,
    Labeled(&'static [u8]),
    Icon(&'static [u8], Hsla),
}

pub(crate) struct Select<'a> {
    pub id: &'static str,
    pub title: &'static str,
    pub labels: Vec<SharedString>,
    pub selected: usize,
    pub open: Option<&'a Cursor>,
    pub disabled: bool,
    pub menu_width: f32,
}

impl Resona {
    /// Settings fields use one focus stop. The cursor moves inside the popup,
    /// while the check always marks the value that is actually in the form.
    pub(crate) fn select_field(
        &self,
        field: Select<'_>,
        cursor: impl Fn(&mut Self) -> Option<&mut Cursor> + Copy + 'static,
        toggle: impl Fn(&mut Self, bool) + Copy + 'static,
        choose: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        self.select_field_with_face(field, SelectFace::Text, cursor, toggle, choose, cx)
    }

    pub(crate) fn select_field_with_face(
        &self,
        field: Select<'_>,
        face: SelectFace,
        cursor: impl Fn(&mut Self) -> Option<&mut Cursor> + Copy + 'static,
        toggle: impl Fn(&mut Self, bool) + Copy + 'static,
        choose: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let Select {
            id,
            title,
            labels,
            selected,
            open,
            disabled,
            menu_width,
        } = field;
        let p = self.palette;
        let shown = open.is_some() && !disabled;
        let menu_id = SharedString::from(format!("{id}-options"));
        let trigger = p
            .control(id, title)
            .role(Role::ComboBox)
            .aria_value(labels[selected].clone())
            .aria_expanded(shown)
            .w_full()
            .min_w_0()
            .h_full();
        let trigger = match face {
            SelectFace::Icon(bytes, ink) => trigger
                .bg(ink.opacity(if shown { 0.15 } else { 0.08 }))
                .when(!shown && !disabled, |d| {
                    d.hover(|style| style.bg(ink.opacity(0.15)))
                })
                .child(icon(bytes, 17.).text_color(ink))
                .when(!shown, |d| {
                    d.tooltip(crate::appearance::hint(
                        format!("{title} · {}", labels[selected]),
                        p,
                    ))
                }),
            face => self
                .setting_field(
                    trigger
                        .px(px(10.))
                        .justify_between()
                        .map(|d| {
                            if let SelectFace::Labeled(bytes) = face {
                                d.child(icon(bytes, 15.).text_color(p.muted))
                            } else {
                                d
                            }
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(labels[selected].clone()),
                        )
                        .child(chevron(shown, p.muted)),
                )
                .when(shown, |d| d.bg(p.field_hover()))
                .when(!disabled, |d| {
                    d.hover(|s| s.bg(p.field_hover()))
                        .focus_visible(|s| s.bg(p.field_hover()).text_color(p.ink))
                }),
        };
        let field = div()
            .relative()
            .flex_none()
            .min_w_0()
            .w_full()
            .h(px(ACTION_HEIGHT));
        if disabled {
            return self.appearance.observe(
                id,
                field.child(trigger.opacity(0.5).tab_stop(false).cursor_default()),
            );
        }
        let choose = Rc::new(choose);
        let confirm = choose.clone();
        let names = Rc::new(labels);
        let labels = names.clone();
        let trigger = trigger
            .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                // GPUI can emit a keyboard click on key-up after we handled key-down.
                if matches!(event, ClickEvent::Keyboard(_)) {
                    return;
                }
                if !shown && let Some(state) = cursor(app) {
                    state.reset(selected);
                    state.scroll.scroll_to_item(selected);
                }
                toggle(app, !shown);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |app, key: &KeyDownEvent, win, cx| {
                let Some(state) = cursor(app) else { return };
                match state.key(key, &names, selected, shown) {
                    Intent::Preview => {
                        state.scroll.scroll_to_item(state.index);
                        toggle(app, true);
                    }
                    Intent::Choose(i) => confirm(app, i, cx),
                    Intent::Close => toggle(app, false),
                    Intent::Tab => {
                        toggle(app, false);
                        cx.notify();
                        return;
                    }
                    Intent::Ignore => return,
                }
                win.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }));
        let trigger = trigger.when_some(open, |trigger, state| {
            let scroll = state.scroll.clone();
            trigger.on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
                if !scroll.bounds().contains(&ev.position) {
                    toggle(app, false);
                    cx.notify()
                }
            }))
        });
        let field = self.appearance.observe(id, field.child(trigger));
        let Some(active) = open else {
            return field;
        };
        let highlighted = active.index;
        let menu = select_menu(menu_id, p, menu_width)
            .role(Role::ListBox)
            .aria_label(title)
            .occlude()
            .children(labels.iter().cloned().enumerate().map(|(i, name)| {
                let choose = choose.clone();
                select_option(
                    p.menu_item((id, i), name.clone())
                        .role(Role::ListBoxOption)
                        .aria_selected(i == selected)
                        .tab_stop(false)
                        .when(i == highlighted, |d| d.aria_active_descendant()),
                    p,
                    name,
                    i == selected,
                    i == highlighted,
                )
                .on_mouse_move(cx.listener(move |app, _, _, cx| {
                    if let Some(state) = cursor(app)
                        && state.index != i
                    {
                        state.index = i;
                        cx.notify()
                    }
                }))
                .on_mouse_down(MouseButton::Left, |_, win, cx| {
                    win.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |app, _, _, cx| choose(app, i, cx)))
            }));
        field.child(active.panel(menu, p.ink).exit_view(move || {
            select_menu("panel-exit-list", p, menu_width).children(
                labels.iter().cloned().enumerate().map(|(i, name)| {
                    select_option(div(), p, name, i == selected, i == highlighted)
                }),
            )
        }))
    }
}

fn select_menu(id: impl Into<ElementId>, p: Palette, width: f32) -> Stateful<Div> {
    option_list()
        .id(id)
        .bg(p.card)
        .w(px(width))
        .rounded(px(13.))
        .p(px(4.))
        .shadow(p.floating_shadow())
}

fn select_option<E: Styled + ParentElement + IntoElement>(
    option: E,
    p: Palette,
    label: SharedString,
    selected: bool,
    highlighted: bool,
) -> E {
    option
        .flex()
        .items_center()
        .justify_between()
        .flex_none()
        .gap(px(7.))
        .rounded(px(9.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(p.ink)
        .when(selected, |d| d.bg(p.active))
        .when(highlighted, |d| d.bg(p.menu_hover()))
        .w_full()
        .h(px(32.))
        .px(px(10.))
        .child(div().min_w_0().truncate().child(label))
        .when(selected, |d| {
            d.child(icon(include_bytes!("../art/Check.svg"), 15.).text_color(p.ink))
        })
}

/// Attach to a relative wrapper containing only the trigger. Keep the menu out of
/// the form layout and its ancestor's scroll mask, even after scrolling the form.
pub(crate) struct Panel {
    options: Stateful<Div>,
    frame: Div,
    anchor: Option<std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>>,
    indicator: Option<AnyElement>,
    scroll: Option<ScrollHandle>,
    key: Option<ElementId>,
    right: bool,
    animated: bool,
    limit: Option<Pixels>,
    exit_view: Option<motion::ExitView>,
}

impl Panel {
    pub fn new(options: Stateful<Div>) -> Self {
        Self {
            options,
            frame: div(),
            anchor: None,
            indicator: None,
            scroll: None,
            key: None,
            right: false,
            animated: true,
            limit: None,
            exit_view: None,
        }
    }

    /// Keep a visual copy available when the real menu leaves the tree. The
    /// copy must contain only presentation, with no focus, actions, or roles.
    fn exit_view(mut self, view: impl Fn() -> Stateful<Div> + 'static) -> Self {
        self.exit_view = Some(Box::new(view));
        self
    }

    pub fn exit_content(
        mut self,
        content: impl Fn(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        let style = self.options.style().clone();
        self.exit_view(move || {
            let mut list = div().id("panel-exit-list");
            *list.style() = style.clone();
            content(list)
        })
    }

    pub fn exit_rows(self, rows: ExitRows) -> Self {
        self.exit_content(move |list| rows.children(list))
    }

    pub fn exits() -> Deferred {
        motion::exits()
    }

    pub fn key(mut self, id: impl Into<ElementId>) -> Self {
        self.key = Some(id.into());
        self
    }

    pub fn frame(mut self, frame: Div) -> Self {
        self.frame = frame;
        self
    }

    /// Full-window overlays keep the outside click target separate from the
    /// trigger. Read the trigger again at prepaint so a resize follows it.
    pub fn at(mut self, anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>) -> Self {
        self.anchor = Some(anchor);
        self
    }

    pub fn align_right(mut self) -> Self {
        self.right = true;
        self
    }

    /// Keep dense, independently updated rows at native scale from frame one.
    pub fn immediate(mut self) -> Self {
        self.animated = false;
        self.exit_view = None;
        self
    }

    pub fn limit(mut self, height: Pixels) -> Self {
        self.limit = Some(height);
        self
    }

    pub fn track(
        mut self,
        scroll: &ScrollHandle,
        bar: &crate::scrollbar::Scrollbar,
        ink: Hsla,
    ) -> Self {
        self.options = self.options.track_scroll(scroll);
        self.scroll = Some(scroll.clone());
        self.indicator = Some(bar.for_content(scroll, ink).into_any_element());
        self
    }

    fn layout(
        self,
        bounds: Bounds<Pixels>,
        amount: f32,
        win: &mut Window,
        cx: &mut App,
        default_scroll: Option<(&ScrollHandle, &crate::scrollbar::Scrollbar)>,
    ) -> (AnyElement, Bounds<Pixels>) {
        let Self {
            options,
            frame,
            anchor,
            indicator,
            scroll: _,
            key: _,
            right,
            animated,
            limit,
            exit_view: _,
        } = self;
        let anchor = anchor.as_ref().map_or(bounds, |a| a.get());
        let viewport = win.viewport_size();
        let inset = px(12.);
        let gap = px(5.);
        let width = (viewport.width - inset * 2.).max(px(0.));
        let above = (anchor.top().min(viewport.height) - inset - gap).max(px(0.));
        let below = (viewport.height - anchor.bottom().max(px(0.)) - inset - gap).max(px(0.));
        let height = above.max(below);
        let list = options
            .min_w(anchor.size.width.min(width))
            .max_w(width)
            .max_h(limit.unwrap_or(height).min(height));
        #[cfg(not(feature = "dock-filter"))]
        let (surface, list) = motion::surface(list, if animated { amount } else { 1. });
        #[cfg(feature = "dock-filter")]
        let surface = if !animated {
            div().relative()
        } else {
            let _ = amount;
            let id = Element::id(&list).expect("picker id");
            crate::motion::popup(
                div().relative(),
                id,
                if right { 1. } else { 0. },
                if above > below { 1. } else { 0. },
                0.055,
            )
        };
        let frame = frame.relative();
        let content = if let Some((scroll, bar)) = default_scroll {
            bar.wrap(frame, list, scroll, win.text_style().color)
        } else {
            frame.child(list.overflow_y_scroll()).children(indicator)
        };
        let mut menu = surface.child(content).into_any_element();
        let measured = menu.layout_as_root(
            size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
            win,
            cx,
        );
        let left = if right {
            anchor.right() - measured.width
        } else {
            anchor.left()
        };
        let x = left.clamp(inset, (viewport.width - inset - measured.width).max(inset));
        let opens_above = measured.height > below && above > below;
        let y = if opens_above {
            anchor.top().min(viewport.height) - gap - measured.height
        } else {
            anchor.bottom().max(px(0.)) + gap
        };
        let area = Bounds::new(point(x.round(), y.round()), measured);
        // Keep the anchor gap and hit targets fixed from the first frame.
        // Only the rounded surface and option opacity animate.
        (menu, area)
    }
}

impl IntoElement for Panel {
    type Element = Deferred;

    fn into_element(self) -> Deferred {
        // A Stateful<Div> always has an element ID. Include its ancestor path
        // so different instances of a field retain independent motion.
        let id = self
            .key
            .clone()
            .or_else(|| Element::id(&self.options))
            .expect("picker options have an element ID");
        motion::slot(id, self)
    }
}

type ExitRow = Box<dyn Fn(usize) -> Stateful<Div>>;

/// Keep the same styling and content for both phases. Attach focus, roles
/// and listeners only to the returned live row, never inside `face`.
#[derive(Default)]
pub(crate) struct ExitRows(Vec<ExitRow>);

impl ExitRows {
    pub fn children<E: ParentElement>(&self, parent: E) -> E {
        parent.children(self.0.iter().enumerate().map(|(i, row)| row(i)))
    }

    pub fn row(
        &mut self,
        mut live: Stateful<Div>,
        face: impl Fn(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Stateful<Div> {
        let style = live.style().clone();
        let live = face(live);
        self.0.push(Box::new(move |index| {
            let mut row = div().id(("panel-exit-row", index));
            *row.style() = style.clone();
            face(row)
        }));
        live
    }
}
