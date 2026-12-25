use super::*;
use std::time::{Duration, Instant};

type Choice = (&'static str, &'static str);

impl Picker {
    fn choices(self, app: &impl PickerHost) -> (&'static [Choice], usize) {
        const fn themes(l: Language) -> [Choice; 3] {
            [
                ("system", l.t("Системная", "System")),
                ("light", l.t("Светлая", "Light")),
                ("dark", l.t("Тёмная", "Dark")),
            ]
        }
        const fn closing(l: Language) -> [Choice; 2] {
            [
                (
                    "tray",
                    if cfg!(target_os = "macos") {
                        l.t("В строку меню", "Hide in Menu Bar")
                    } else {
                        l.t("В трей", "Hide in tray")
                    },
                ),
                ("quit", l.t("Завершить приложение", "Quit the app")),
            ]
        }
        const THEMES: [[Choice; 3]; 2] = [themes(Language::Ru), themes(Language::En)];
        const CLOSE: [[Choice; 2]; 2] = [closing(Language::Ru), closing(Language::En)];
        let l = usize::from(app.picker_language() == Language::En);
        let prefs = app.picker_prefs();
        let (values, current): (&[Choice], &str) = match self {
            Self::Language | Self::Setup => (
                &[("ru", "Русский"), ("en", "English")],
                app.picker_language().code(),
            ),
            Self::Theme => (&THEMES[l], prefs["theme"].as_str().unwrap_or("system")),
            Self::Distance | Self::Repulsion => {
                let labels: &'static [Choice] = match (self, l) {
                    (Self::Distance, 0) => {
                        &[("190", "Короткие"), ("230", "Средние"), ("330", "Длинные")]
                    }
                    (Self::Distance, _) => &[("190", "Short"), ("230", "Medium"), ("330", "Long")],
                    (_, 0) => &[("200", "Слабое"), ("650", "Среднее"), ("1800", "Сильное")],
                    _ => &[("200", "Low"), ("650", "Medium"), ("1800", "High")],
                };
                return (labels, app.graph_choice(self));
            }
            Self::NotificationTime => (
                if l == 0 {
                    &[("5", "5 секунд"), ("10", "10 секунд"), ("20", "20 секунд")]
                } else {
                    &[
                        ("5", "5 seconds"),
                        ("10", "10 seconds"),
                        ("20", "20 seconds"),
                    ]
                },
                crate::notification::duration_setting(prefs),
            ),
            Self::Close => (
                &CLOSE[l],
                if prefs["quitToTray"] == false {
                    "quit"
                } else {
                    "tray"
                },
            ),
        };
        let index = values
            .iter()
            .position(|v| v.0 == current)
            .unwrap_or_default();
        (values, index)
    }

    fn showing(self, app: &impl PickerHost) -> bool {
        if self == Self::Setup {
            app.language_list()
        } else {
            app.picker_state().menu == Some(self)
        }
    }

    fn show<H: PickerHost>(
        self,
        app: &mut H,
        slot: Option<usize>,
        win: &mut Window,
        cx: &mut Context<H>,
    ) {
        if self == Self::Setup {
            app.set_language_list(slot.is_some());
        } else {
            app.picker_state_mut().menu = slot.map(|_| self);
        }
        self.focus(app, cx)[slot.map_or(0, |i| i + 1)].focus(win, cx);
        cx.notify();
    }

    // The trigger is the only Tab stop. A single visible option has real
    // focus so AccessKit reports it even when the list is a deferred sibling.
    fn focus<'a>(self, app: &'a impl PickerHost, cx: &App) -> &'a [FocusHandle; 4] {
        app.picker_state().picker_focus[self as usize]
            .get_or_init(|| std::array::from_fn(|slot| cx.focus_handle().tab_stop(slot == 0)))
    }

    fn key<H: PickerHost>(
        self,
        app: &mut H,
        ev: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<H>,
    ) {
        let key = &ev.keystroke;
        let (values, selected) = self.choices(app);
        let open = self.showing(app);
        let active = self.focus(app, cx)[1..]
            .iter()
            .position(|h| h.is_focused(win))
            .unwrap_or(selected);
        let next = match key.key.as_str() {
            "enter" | "space" if open => {
                self.show(app, None, win, cx);
                app.commit_choice(self, values[active].0, cx);
                cx.stop_propagation();
                return;
            }
            "escape" | "tab" if open => {
                self.show(app, None, win, cx);
                if key.key == "tab" {
                    if key.modifiers.shift {
                        win.focus_prev(cx)
                    } else {
                        win.focus_next(cx)
                    }
                }
                cx.stop_propagation();
                return;
            }
            "up" | "down" | "home" | "end" | "enter" | "space" if !open => selected,
            "up" => active.saturating_sub(1),
            "down" => (active + 1).min(values.len() - 1),
            "home" => 0,
            "end" => values.len() - 1,
            _ if !key.modifiers.alt
                && !key.modifiers.control
                && !key.modifiers.platform
                && key.key.chars().count() == 1 =>
            {
                let now = Instant::now();
                let mut text = app
                    .picker_state_mut()
                    .search
                    .take()
                    .filter(|(menu, time, _)| {
                        *menu == self && now.duration_since(*time) < Duration::from_millis(550)
                    })
                    .map(|(_, _, s)| s)
                    .unwrap_or_default();
                let character = key.key.to_lowercase();
                text.push_str(&character);
                let query = if text.chars().all(|c| character.starts_with(c)) {
                    &character
                } else {
                    &text
                };
                let found = values
                    .iter()
                    .position(|(_, label)| label.to_lowercase().starts_with(query));
                app.picker_state_mut().search = Some((self, now, text));
                let Some(i) = found else {
                    cx.stop_propagation();
                    return;
                };
                i
            }
            _ => return,
        };
        self.show(app, Some(next), win, cx);
        cx.stop_propagation();
    }
}

pub(crate) trait PickerHost: Sized + 'static {
    fn graph_choice(&self, _: Picker) -> usize {
        1
    }
    fn picker_language(&self) -> Language;
    fn picker_prefs(&self) -> &Value;
    fn picker_state(&self) -> &Appearance;
    fn picker_state_mut(&mut self) -> &mut Appearance;
    fn language_list(&self) -> bool;
    fn set_language_list(&mut self, open: bool);
    fn commit_choice(&mut self, menu: Picker, value: &'static str, cx: &mut Context<Self>);

    fn picker_trigger(
        &self,
        menu: Picker,
        trigger: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let show = menu.showing(self);
        let (values, idx) = menu.choices(self);
        trigger
            .track_focus(&menu.focus(self, cx)[0])
            .role(Role::ComboBox)
            .aria_expanded(show)
            .aria_value(values[idx].1)
            .on_key_down(cx.listener(move |app, ev, win, cx| menu.key(app, ev, win, cx)))
            .on_click(cx.listener(move |app, event: &ClickEvent, win, cx| {
                if !matches!(event, ClickEvent::Keyboard(_)) {
                    menu.show(app, (!show).then_some(idx), win, cx);
                }
            }))
    }

    fn picker_option(
        &self,
        menu: Picker,
        i: usize,
        value: &'static str,
        button: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        button
            .role(Role::ListBoxOption)
            .track_focus(&menu.focus(self, cx)[i + 1])
            .tab_stop(false)
            .on_key_down(cx.listener(move |app, ev, win, cx| menu.key(app, ev, win, cx)))
            .on_click(cx.listener(move |app, _, win, cx| {
                menu.show(app, None, win, cx);
                app.commit_choice(menu, value, cx);
            }))
    }
}

impl PickerHost for Resona {
    fn graph_choice(&self, menu: Picker) -> usize {
        self.graph_choice_index(menu)
    }
    fn picker_language(&self) -> Language {
        self.lang
    }
    fn picker_prefs(&self) -> &Value {
        self.profile.library.settings()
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
        self.set_choice(menu, value, cx);
    }
}

struct Hint(SharedString, Palette);
#[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
thread_local! {
    pub(crate) static HINT_FRAME: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
}
impl Render for Hint {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let surface = div();
        #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
        let surface = surface.on_children_prepainted(|bounds, _, _| {
            let mut rect = bounds[0];
            rect.origin -= point(px(9.), px(5.));
            rect.size.width += px(18.);
            rect.size.height += px(10.);
            HINT_FRAME.set(Some(rect));
        });
        surface
            .id("resona-hint")
            .map(|d| crate::motion::popup(d, "resona-hint-motion", 0.5, 1., 0.05))
            .role(Role::Tooltip)
            .rounded(px(8.))
            .px(px(9.))
            .py(px(5.))
            .shadow(self.1.floating_shadow())
            .max_w((win.viewport_size().width - px(12.)).clamp(px(1.), px(252.)))
            .text_size(px(12.))
            .font_family(crate::style::FONT)
            .line_height(px(18.))
            .text_color(self.1.ink)
            .bg(self.1.card)
            .child(self.0.clone())
    }
}
pub(crate) fn hint(
    text: impl Into<SharedString>,
    p: Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Hint(text.clone(), p)).into()
}

impl Palette {
    fn switch_colors(self, enabled: bool) -> (Hsla, Hsla, Hsla) {
        if self.glass && self.ink.l > 0.5 {
            // Light thumb, with the selected accent in the track. Keep the
            // track dense enough to separate the thumb from bright content.
            let (tone, rest, over) = if enabled {
                (self.accent, 0.56, 0.61)
            } else {
                (self.muted, 0.49, 0.56)
            };
            let fill = |alpha| self.bg.blend(tone.opacity(alpha)).opacity(0.95);
            return (fill(rest), fill(over), self.ink);
        }
        if enabled {
            let (rest, hover) = self.accent_fills();
            (rest, hover, self.bg)
        } else {
            (
                self.bg.blend(self.muted.opacity(0.69)),
                self.bg.blend(self.muted.opacity(0.82)),
                white(),
            )
        }
    }

    pub(crate) fn switch_face(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
        available: bool,
    ) -> Stateful<Div> {
        self.switch_with_motion(
            key,
            label,
            enabled,
            available,
            resona_platform::preferences::current().reduce_motion,
        )
    }

    pub(super) fn switch_with_motion(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
        available: bool,
        reduce_motion: bool,
    ) -> Stateful<Div> {
        let p = *self;
        let (background, hover, knob) = p.switch_colors(enabled);
        let thumb = div().rounded_full().size(px(20.)).flex_none().bg(knob);
        let offset = px(if enabled { 18. } else { 0. });
        let thumb = if reduce_motion {
            thumb.ml(offset).into_any_element()
        } else {
            thumb
                .with_spring(
                    "switch-thumb",
                    SpringAnimation::new(SpringConfig::new(740., 37., 1.)).to(offset),
                    |thumb, offset| thumb.ml(offset),
                )
                .into_any_element()
        };
        p.control(key, label)
            .role(Role::Switch)
            .aria_toggled(enabled.into())
            .flex_none()
            .w(px(42.))
            .h(px(ACTION_HEIGHT))
            .rounded(px(12.))
            .group("switch")
            .when(!available, |el| {
                el.opacity(0.55).cursor_default().tab_stop(false)
            })
            .when(available, |el| {
                el.focus_visible(move |s| {
                    s.shadow(vec![
                        BoxShadow::new(px(0.), px(0.), p.ink.opacity(0.8))
                            .spread_radius(px(1.5))
                            .inset(),
                    ])
                })
            })
            .child(
                div()
                    .rounded_full()
                    .bg(background)
                    .when(available, |track| {
                        track.group_hover("switch", |s| s.bg(hover))
                    })
                    .w(px(42.))
                    .h(px(crate::settings::SWITCH_HEIGHT))
                    .p(px(2.))
                    .flex()
                    .items_center()
                    .child(thumb),
            )
    }
}

impl Resona {
    pub(crate) fn switch_control(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
    ) -> Stateful<Div> {
        self.palette.switch_face(key, label, enabled, true)
    }

    pub(super) fn display_switch(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
        staged: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.switch_control(key, label, enabled)
            .on_click(cx.listener(move |app, _, _, cx| {
                if staged {
                    app.appearance
                        .stage(app.profile.library.settings(), key, (!enabled).into());
                    cx.notify();
                } else {
                    app.save_setting(json!({(key):!enabled}), cx);
                }
            }))
    }

    pub(super) fn swatches(&self, title: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let selected = accent(self.profile.library.settings()).id;
        let l = self.lang;
        div()
            .id("accent-group")
            .role(Role::RadioGroup)
            .aria_label(title)
            .flex()
            .items_center()
            .gap(px(3.))
            .w(px(189.))
            .flex_none()
            .children(ACCENTS.iter().enumerate().map(|(i, color)| {
                let selected = color.id == selected;
                let label = l.t(color.ru, color.en);
                let tone = Hsla::from(rgb(color.tone));
                let swatch = div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .size(px(28.))
                    .rounded_full()
                    .when(selected, |d| d.bg(tone))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .items_center()
                            .size(px(24.))
                            .rounded_full()
                            .when(selected, |d| d.bg(white()))
                            .child(div().size(px(20.)).bg(tone).rounded_full().when(
                                !selected,
                                |d| {
                                    d.shadow(vec![BoxShadow {
                                        color: black().opacity(0.1),
                                        offset: point(px(0.), px(0.)),
                                        blur_radius: px(0.),
                                        spread_radius: crate::style::EDGE_WIDTH,
                                        inset: true,
                                    }])
                                },
                            )),
                    );
                p.button(("accent", i), label)
                    .role(Role::RadioButton)
                    .aria_toggled(selected.into())
                    .w(px(29.))
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .child(swatch)
                    .tooltip(hint(label, p))
                    .on_key_down(cx.listener(move |app, key: &KeyDownEvent, win, cx| {
                        let next = match key.keystroke.key.as_str() {
                            "left" | "up" => (i + ACCENTS.len() - 1) % ACCENTS.len(),
                            "right" | "down" => (i + 1) % ACCENTS.len(),
                            _ => return,
                        };
                        cx.stop_propagation();
                        app.save_setting(json!({"accent":ACCENTS[next].id}), cx);
                        if i == ACCENTS.len() - 1 && next == 0 {
                            for _ in 1..ACCENTS.len() {
                                win.focus_prev(cx);
                            }
                        } else if i == 0 && next == ACCENTS.len() - 1 {
                            for _ in 1..ACCENTS.len() {
                                win.focus_next(cx);
                            }
                        } else if next > i {
                            win.focus_next(cx);
                        } else {
                            win.focus_prev(cx);
                        }
                    }))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.save_setting(json!({"accent":color.id}), cx)
                    }))
            }))
    }

    pub(super) fn set_choice(&mut self, menu: Picker, value: &'static str, cx: &mut Context<Self>) {
        self.appearance.menu = None;
        match menu {
            Picker::Setup => self.pick_language(
                if value == "ru" {
                    Language::Ru
                } else {
                    Language::En
                },
                cx,
            ),
            Picker::Language => {
                let lang = if value == "ru" {
                    Language::Ru
                } else {
                    Language::En
                };
                if let Err(err) = self.set_ui_language(lang) {
                    self.error = Some(err.to_string());
                }
            }
            Picker::Theme => self.save_setting(json!({"theme":value}), cx),
            Picker::NotificationTime => self.save_setting(json!({"notificationSeconds":value}), cx),
            Picker::Close => self.save_setting(json!({"quitToTray":value=="tray"}), cx),
            Picker::Distance | Picker::Repulsion => self.set_graph_choice(menu, value, cx),
        }
        cx.notify();
    }

    pub(crate) fn picker(&self, menu: Picker, title: &'static str, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let id = match menu {
            Picker::Language | Picker::Setup => "ui-language",
            Picker::Theme => "theme-picker",
            Picker::Close => "close-picker",
            Picker::NotificationTime => "notification-time",
            Picker::Distance => "graph-distance",
            Picker::Repulsion => "graph-repulsion",
        };
        let graph = matches!(menu, Picker::Distance | Picker::Repulsion);
        // Onest's Cyrillic option labels take about three more pixels at
        // 13px. Keep the text, hit area and right-hand icon aligned by
        // taking that space out of the gap in the intrinsic-width menus.
        let compact_gap = graph && self.lang == Language::Ru;
        let height = px(if graph { 32. } else { ACTION_HEIGHT });
        let (values, idx) = menu.choices(self);
        let (_, selected) = values[idx];
        let show = menu.showing(self);
        let trigger = p
            .control(id, title)
            .flex_none()
            .h(height)
            .when(!graph, |d| d.w_full())
            .when(graph, |d| {
                d.max_w_full()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(compact_gap, |d| d.gap(px(4.)))
            .px(px(if graph { 9. } else { 10. }))
            .justify_start()
            .map(|control| self.setting_field(control))
            .when(show, |d| d.bg(p.field_hover()))
            .hover(|d| d.bg(p.field_hover()))
            .when(menu == Picker::Language, |d| {
                d.child(icon(include_bytes!("../../art/Globe.svg"), 15.).text_color(p.muted))
            })
            .child(
                div()
                    .when(!graph, |d| d.flex_1())
                    .min_w_0()
                    .truncate()
                    .child(selected),
            )
            .child(crate::picker::chevron(
                show,
                if graph { p.ink } else { p.muted },
            ));
        let width = if matches!(menu, Picker::Close | Picker::NotificationTime) {
            210.
        } else {
            192.
        };
        let mut picker = div()
            .relative()
            .flex()
            .when(!graph, |d| d.w(px(width)).max_w(relative(0.52)))
            .when(graph, |d| d.max_w(px(136.)).flex_none())
            .h(height)
            .child(self.picker_trigger(menu, trigger, cx));
        if graph {
            picker = self.appearance.observe(id, picker);
        }
        if show {
            // Mouse-down outside the list precedes the trigger's click. Let
            // that click toggle once, even when GPUI redraws between events.
            let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
            let anchor = bounds.clone();
            picker = picker.on_children_prepainted(move |children, _, _| {
                if let Some(trigger) = children.first() {
                    anchor.set(*trigger);
                }
            });
            let mut rows = crate::picker::ExitRows::default();
            let options = self
                .appearance
                .observe("display-options", div())
                .id("display-options")
                .role(Role::ListBox)
                .aria_label(title)
                .when(!graph, |d| d.w(px(width)))
                .flex()
                .flex_col()
                .p(px(4.))
                .rounded(px(13.))
                .bg(p.card)
                .occlude()
                .shadow(p.floating_shadow())
                .on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                    if !bounds.get().contains(&event.position) {
                        app.escape_appearance(cx);
                    }
                }))
                .children(values.iter().enumerate().map(|(i, &(value, label))| {
                    self.picker_option(menu, i, value, p.button(("display-option", i), label), cx)
                        .aria_selected(i == idx)
                        .flex_none()
                        .h(px(32.))
                        .flex()
                        .whitespace_nowrap()
                        .gap(px(if compact_gap { 7. } else { 10. }))
                        .px(px(8.))
                        .rounded(px(9.))
                        .justify_between()
                        .map(|option| {
                            rows.row(option, move |option| {
                                option.child(label).when(i == idx, |d| {
                                    d.bg(p.active).child(
                                        icon(include_bytes!("../../art/Check.svg"), 15.)
                                            .text_color(p.ink),
                                    )
                                })
                            })
                        })
                }));
            picker = picker.child(crate::picker::Panel::new(options).key(id).exit_rows(rows));
        }
        picker
    }
}
