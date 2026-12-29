use gpui::{prelude::*, *};
#[cfg(all(test, windows, feature = "gpu-probe"))]
mod dpi;
mod icons;
#[cfg(all(test, windows, feature = "dock-filter", feature = "gpu-probe"))]
mod materials;
#[cfg(test)]
pub(crate) mod typography;

pub(crate) use icons::with_icon_svg;

pub const FONT: &str = "Onest";
pub(crate) const WINDOW_CONTROL: Pixels = px(32.);
pub const EDGE_WIDTH: Pixels = px(0.5);

#[cfg(feature = "test-channel")]
#[derive(IntoElement)]
struct Blueprint;

#[cfg(feature = "test-channel")]
impl RenderOnce for Blueprint {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        use std::{cell::RefCell, collections::BTreeMap, sync::Arc};
        thread_local! {
            static TILES: RefCell<BTreeMap<u32, Arc<RenderImage>>> = RefCell::default();
        }
        // The 256px blueprint includes a 2/32 transparent app-icon gutter.
        // Filter the visible square once per display scale. A single bilinear
        // GPU sample at that reduction ratio misses most of the rounded edge.
        let side = (22. * win.scale_factor()).round().max(1.) as u32;
        let tile = TILES.with_borrow_mut(|tiles| {
            tiles
                .entry(side)
                .or_insert_with(|| {
                    let source = image::load_from_memory(include_bytes!("../art/test.png"))
                        .expect("bundled Test icon must decode")
                        .into_rgba8();
                    let visible = image::imageops::crop_imm(&source, 16, 16, 224, 224);
                    let mut pixels = image::imageops::resize(
                        &*visible,
                        side,
                        side,
                        image::imageops::FilterType::Lanczos3,
                    );
                    for pixel in pixels.pixels_mut() {
                        pixel.0.swap(0, 2);
                    }
                    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
                })
                .clone()
        });
        img(tile).size(px(22.)).flex_none()
    }
}
struct Onest;
impl Global for Onest {}

/// Register once per GPUI app, before creating text layouts in any window.
pub fn init_fonts(cx: &mut App) {
    if cx.has_global::<Onest>() {
        return;
    }
    // Keep the same antialiasing on opaque surfaces and on alpha layers.
    // Otherwise the same Onest glyph gains colored edges when glass is off.
    #[cfg(windows)]
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    cx.text_system()
        .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../fonts/Onest.ttf"
        ))])
        .expect("the embedded Onest typeface must load");
    cx.set_global(Onest);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Ru,
    En,
    Es,
    Pt,
    Zh,
}
impl Language {
    pub const ALL: [Self; 5] = [Self::Ru, Self::En, Self::Es, Self::Pt, Self::Zh];

    pub fn from_code(code: &str) -> Option<Self> {
        let base = code.split(['-', '_']).next()?;
        Self::ALL
            .into_iter()
            .find(|lang| base.eq_ignore_ascii_case(lang.code()))
    }

    pub fn t(self, ru: &'static str, en: &'static str) -> &'static str {
        // The existing English source strings are the catalog keys. Load
        // translations only for a locale that needs them, once per process.
        use std::{collections::HashMap, sync::LazyLock};
        static CATALOG: LazyLock<HashMap<String, [String; 3]>> = LazyLock::new(|| {
            serde_json::from_str(include_str!("style/locales.json"))
                .expect("validated desktop translations")
        });
        let column = match self {
            Self::Ru => return ru,
            Self::En => return en,
            Self::Es => 0,
            Self::Pt => 1,
            Self::Zh => 2,
        };
        CATALOG.get(en).map_or(en, |row| row[column].as_str())
    }
    pub(crate) fn object_type(self, key: &str, plural: bool) -> &'static str {
        use resona_library::objects::type_label;
        self.t(
            type_label(key, true, plural),
            type_label(key, false, plural),
        )
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::Zh => "zh",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ru => "Русский",
            Self::En => "English",
            Self::Es => "Español",
            Self::Pt => "Português",
            Self::Zh => "简体中文",
        }
    }
}

#[cfg(test)]
mod translation_tests {
    use super::Language;

    #[test]
    fn locale_variants_and_settings_labels() {
        for (locale, lang, label) in [
            ("ru-RU", Language::Ru, "Настройки"),
            ("en_US", Language::En, "Settings"),
            ("es-MX", Language::Es, "Ajustes"),
            ("pt-BR", Language::Pt, "Configurações"),
            ("zh-Hans", Language::Zh, "设置"),
        ] {
            assert_eq!(Language::from_code(locale), Some(lang));
            assert_eq!(lang.t("Настройки", "Settings"), label);
            assert_eq!(Language::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Language::from_code("unknown"), None);
    }

    #[test]
    fn translated_templates_keep_every_placeholder() {
        let rows: std::collections::HashMap<String, [String; 3]> =
            serde_json::from_str(include_str!("style/locales.json")).unwrap();
        let pattern = regex::Regex::new(r"\{[^{}]+\}").unwrap();
        let slots = |s: &str| {
            let mut keys: Vec<_> = pattern
                .find_iter(s)
                .map(|m| m.as_str().to_owned())
                .collect();
            keys.sort();
            keys
        };
        for (key, translations) in rows {
            for value in translations {
                assert!(!value.is_empty(), "{key}");
                assert_eq!(slots(&key), slots(&value), "{key} → {value}");
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub glass: bool,
    pub ink: Hsla,
    pub muted: Hsla,
    pub bg: Hsla,
    pub panel: Hsla,
    pub card: Background,
    pub setup: Hsla,
    pub accent: Hsla,
    pub active: Hsla,
    pub selected: Hsla,
    pub secondary: Hsla,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let color = |light, dark_color| Hsla::from(rgb(if dark { dark_color } else { light }));
        let ink = color(0x111111, 0xffffff);
        Self {
            glass: false,
            ink,
            muted: color(0x515151, 0xc2c2c2),
            bg: color(0xffffff, 0x000000),
            panel: color(0xf4f4f4, 0x181818),
            card: color(0xffffff, 0x141414).into(),
            setup: color(0xf5f5f5, 0x000000),
            accent: color(0x00733e, 0x44ea98),
            active: ink.opacity(0.08),
            selected: color(0xffffff, 0x404040),
            secondary: color(0xebebeb, 0x272727),
        }
    }

    /// Keep a solid palette until the platform has accepted the glass material.
    /// Field and hover alphas match the light/dark pair in ui/appearance.css.
    pub fn with_glass(mut self) -> Self {
        let dark = self.ink.l > 0.5;
        let pigment = if dark { white() } else { black() };
        self.glass = true;
        self.panel = pigment.opacity(if dark { 0.095 } else { 0.065 });
        self.secondary = self.panel;
        self.active = pigment.opacity(if dark { 0.15 } else { 0.105 });
        self.selected = white().opacity(if dark { 0.16 } else { 0.91 });
        self.card = self.popup_surface(28.);
        self
    }

    pub(crate) fn popup_surface(self, radius: f32) -> Background {
        // D3D11 and Metal dispatch on exact filter codes, independently of
        // the panel's corner radius. Other values would paint only the tint.
        let radius = match radius {
            8. | 14. | 28. => radius,
            _ => {
                debug_assert!(false, "unsupported backdrop radius {radius}");
                28.
            }
        };
        if self.glass && cfg!(feature = "dock-filter") {
            let tint = if self.ink.l > 0.5 {
                Hsla::from(rgb(0x202023)).opacity(0.48)
            } else {
                white().opacity(0.53)
            };
            backdrop(radius, tint)
        } else {
            self.card
        }
    }

    pub fn graph_fill(self) -> Hsla {
        white().opacity(if self.ink.l > 0.5 { 0.11 } else { 0.46 })
    }

    pub fn graph_hover(self) -> Hsla {
        if self.ink.l > 0.5 {
            white().opacity(0.17)
        } else {
            black().opacity(0.08)
        }
    }

    pub fn graph_surface(self) -> Background {
        if self.glass {
            backdrop(28., self.graph_fill())
        } else {
            self.card
        }
    }

    pub fn hairline(self) -> BoxShadow {
        let dark = self.ink.l > 0.5;
        let alpha = if dark { 0.12 } else { 0.09 };
        let edge = if dark { white() } else { black() };
        BoxShadow::new(px(0.), px(0.), edge.opacity(alpha))
            .spread_radius(EDGE_WIDTH)
            .inset()
    }

    /// ui/appearance.css --hairline and --surface-edge, shared by dock controls.
    pub fn dock_shadow(self) -> Vec<BoxShadow> {
        let dark = self.ink.l > 0.5;
        vec![
            BoxShadow::new(
                px(0.),
                px(3.),
                black().opacity(if dark { 0.35 } else { 0.10 }),
            )
            // The GPUI shader takes sigma, half the CSS blur radius.
            .blur_radius(px(8.)),
            self.hairline(),
        ]
    }

    /// The inset stroke is also safe on clipped native islands. Never put
    /// an exterior shadow in their transparent margins.
    pub fn floating_edge(self) -> BoxShadow {
        let edge = if self.ink.l > 0.5 {
            white().opacity(0.20)
        } else {
            black().opacity(0.17)
        };
        BoxShadow::new(px(0.), px(0.), edge)
            .spread_radius(EDGE_WIDTH)
            .inset()
    }

    /// ui/floating-surfaces.css --floating-edge for popovers within a window.
    pub fn floating_shadow(self) -> Vec<BoxShadow> {
        let dark = self.ink.l > 0.5;
        vec![
            BoxShadow::new(
                px(0.),
                px(10.),
                black().opacity(if dark { 0.40 } else { 0.14 }),
            )
            .blur_radius(px(16.)),
            BoxShadow::new(
                px(0.),
                px(2.),
                black().opacity(if dark { 0.30 } else { 0.09 }),
            )
            .blur_radius(px(3.)),
            self.floating_edge(),
        ]
    }

    pub fn scrim(self) -> Background {
        let dark = self.ink.l > 0.5;
        if self.glass && cfg!(feature = "dock-filter") {
            backdrop(8., black().opacity(if dark { 0.24 } else { 0.12 }))
        } else {
            black().opacity(if dark { 0.37 } else { 0.20 }).into()
        }
    }

    pub fn tab(
        self,
        id: impl Into<ElementId>,
        title: &'static str,
        current: bool,
    ) -> Stateful<Div> {
        let dark = self.ink.l > 0.5;
        let (selected, hover) = match (self.glass, dark) {
            (true, true) => (white().opacity(0.13), white().opacity(0.07)),
            (true, false) => (self.ink.opacity(0.08), self.ink.opacity(0.05)),
            (false, true) => (rgb(0x292929).into(), rgb(0x1d1d1d).into()),
            (false, false) => (rgb(0xebebeb).into(), rgb(0xf4f4f4).into()),
        };
        self.control(id, title)
            .aria_toggled(current.into())
            .text_color(if current { self.ink } else { self.muted })
            .when(current, |el| {
                el.font_weight(FontWeight::MEDIUM).bg(selected)
            })
            .when(!current, |el| {
                el.hover(move |s| s.bg(hover).text_color(self.ink))
                    .focus_visible(move |s| s.bg(hover).text_color(self.ink))
            })
            .child(title)
    }

    /// One sliding thumb under equally sized label hitboxes. Hover changes
    /// the label contrast without painting a second selection.
    pub fn segments(self, id: &'static str, count: usize, index: usize, radius: f32) -> Div {
        div()
            .relative()
            .flex()
            .items_center()
            .h(px(34.))
            .p(px(3.))
            .rounded(px(11.))
            .bg(if self.glass {
                self.secondary
            } else {
                self.active
            })
            .child(crate::motion::segment_thumb(
                id,
                count,
                index,
                radius,
                self.selected,
            ))
    }

    pub fn segment(
        self,
        id: impl Into<ElementId>,
        name: &'static str,
        selected: bool,
    ) -> Stateful<Div> {
        self.control(id, name)
            .aria_selected(selected)
            .h(px(28.))
            .min_w_0()
            .rounded(px(8.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if selected { self.ink } else { self.muted })
            .hover(|s| s.text_color(self.ink))
            .focus_visible(|s| s.text_color(self.ink).underline())
            .child(name)
    }

    pub(crate) fn setting_surface<T: Styled>(self, control: T) -> T {
        let p = self;
        if p.glass || p.ink.l > 0.5 {
            control.bg(p.secondary)
        } else {
            control.bg(white()).shadow(vec![
                BoxShadow::new(px(0.), px(1.), black().opacity(0.09)).blur_radius(px(2.)),
                p.hairline(),
            ])
        }
    }

    /// Filled buttons keep a solid fill over both the page and a raised
    /// panel. Only glass controls inherit the material below the button.
    pub fn secondary_action(self, button: Stateful<Div>, enabled: bool) -> Stateful<Div> {
        if !enabled {
            return button
                .bg(self.secondary)
                .text_color(self.muted)
                .cursor_default()
                .tab_stop(false);
        }
        button
            .bg(self.secondary)
            .text_color(self.ink)
            .hover(|s| s.bg(self.secondary_hover()))
            .focus_visible(|s| s.bg(self.secondary_hover()))
    }

    pub(crate) fn secondary_hover(self) -> Hsla {
        if self.glass {
            self.active
        } else if self.ink.l > 0.5 {
            rgb(0x343434).into()
        } else {
            rgb(0xe0e0e0).into()
        }
    }

    pub fn secondary_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        self.secondary_action(self.control(id, label), true)
    }

    pub(crate) fn danger_text(self) -> Hsla {
        rgb(if self.ink.l > 0.5 { 0xff767e } else { 0xb6293a }).into()
    }

    pub(crate) fn danger_secondary(self, button: Stateful<Div>, enabled: bool) -> Stateful<Div> {
        if !enabled {
            return self.secondary_action(button, false);
        }
        let red = self.danger_text();
        let (idle, hover, pressed) = if self.ink.l > 0.5 {
            let tint: Hsla = rgb(0xd67880).into();
            (tint.opacity(0.07), tint.opacity(0.11), tint.opacity(0.16))
        } else {
            (red.opacity(0.11), red.opacity(0.19), red.opacity(0.25))
        };
        button
            .bg(idle)
            .text_color(red)
            .hover(move |s| s.bg(hover).text_color(red))
            .active(move |s| s.bg(pressed).text_color(red))
            .focus_visible(move |s| {
                s.bg(hover).text_color(red).shadow(vec![
                    BoxShadow::new(px(0.), px(0.), red.opacity(0.8))
                        .spread_radius(EDGE_WIDTH)
                        .inset(),
                ])
            })
    }

    pub(crate) fn accent_secondary(self, button: Stateful<Div>, enabled: bool) -> Stateful<Div> {
        let color = if self.ink.l > 0.5 {
            self.accent
        } else {
            self.accent.blend(black().opacity(0.10))
        };
        button
            .text_color(color)
            .when(enabled, |b| b.hover(|s| s.bg(self.accent.opacity(0.14))))
            .when(!enabled, |b| {
                b.opacity(0.5).cursor_default().tab_stop(false)
            })
    }

    pub fn field_hover(self) -> Hsla {
        if self.glass {
            self.active
        } else if self.ink.l > 0.5 {
            rgb(0x343434).into()
        } else {
            // The light field sits above the settings card. Keep its fill
            // opaque so the card and the field's own shadow never bleed in.
            rgb(0xf5f5f5).into()
        }
    }

    pub fn setting_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        self.control(id, label)
            .hover(|style| style.bg(self.field_hover()))
            .focus_visible(|style| style.bg(self.field_hover()).text_color(self.ink))
    }

    /// One localized action name for the tooltip and assistive technology.
    pub(crate) fn icon_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let label = label.into();
        self.button(id, label.clone())
            .tooltip(crate::appearance::hint(label, self))
    }

    pub fn button(self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        let hover = if !self.glass && self.ink.l < 0.5 {
            self.ink.opacity(0.05)
        } else {
            self.active
        };
        self.control(id, label)
            .hover(|style| style.bg(hover))
            .focus_visible(|style| style.bg(hover).text_color(self.ink))
    }

    // Keep the hovered row lighter than the saved choice in both themes.
    pub(crate) fn menu_hover(self) -> Hsla {
        if self.ink.l > 0.5 {
            self.ink.opacity(self.active.a + 0.05)
        } else {
            self.ink.opacity(0.05)
        }
    }

    pub(crate) fn menu_item(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let hover = self.menu_hover();
        self.control(id, label)
            .hover(|style| style.bg(hover))
            .focus_visible(|style| style.bg(hover).text_color(self.ink))
    }

    /// The row owns focus, the accessible name, and the click handler.
    pub(crate) fn checkbox(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: Toggled,
        enabled: bool,
    ) -> Stateful<Div> {
        self.checkbox_control(id, label, state, enabled, 18., 5.)
    }

    fn checkbox_control(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: Toggled,
        enabled: bool,
        side: f32,
        radius: f32,
    ) -> Stateful<Div> {
        let selected = state != Toggled::False;
        let fill = if enabled { self.accent } else { self.muted };
        let hover = fill.blend(self.ink.opacity(0.12));
        let outline = self.muted.opacity(if enabled { 0.82 } else { 0.55 });
        let symbol = |id, bytes, visible| {
            animate_control(
                div()
                    .id(id)
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if visible { 1. } else { 0. })
                    .child(icon(bytes, side - 4.).text_color(self.bg)),
            )
        };
        let mark = animate_control(
            div()
                .id("checkbox-mark")
                .relative()
                .size(px(side))
                .flex_none()
                .rounded(px(radius))
                .border(px(1.))
                .border_color(if selected { fill } else { outline })
                .bg(if selected { fill } else { transparent_black() })
                .when(enabled, |mark| {
                    mark.group_hover("checkbox", |style| {
                        style.border_color(fill).bg(if selected {
                            hover
                        } else {
                            fill.opacity(0.12)
                        })
                    })
                })
                .child(symbol(
                    "checkbox-check",
                    include_bytes!("../art/Check.svg").as_slice(),
                    state == Toggled::True,
                ))
                .child(symbol(
                    "checkbox-mixed",
                    include_bytes!("../art/Minus.svg").as_slice(),
                    state == Toggled::Mixed,
                )),
        );
        self.checkbox_frame(id, label, state, enabled).child(mark)
    }

    pub(crate) fn checkbox_frame(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: Toggled,
        enabled: bool,
    ) -> Stateful<Div> {
        self.control(id, label)
            .group("checkbox")
            .role(Role::CheckBox)
            .aria_toggled(state)
            .when(!enabled, |row| {
                row.cursor_default().tab_stop(false).text_color(self.muted)
            })
    }

    /// Primary and destructive actions follow ui/appearance.css. A secondary
    /// hover on an inverted label would make its text disappear in dark mode.
    pub fn primary(self, button: Stateful<Div>, enabled: bool) -> Stateful<Div> {
        self.action_fill(button, enabled, false)
    }

    pub(crate) fn accent_fills(self) -> (Hsla, Hsla) {
        if self.glass {
            (self.accent.opacity(0.88), self.accent.opacity(0.96))
        } else {
            (self.accent, self.accent.blend(self.ink.opacity(0.12)))
        }
    }

    pub fn action_fill(self, button: Stateful<Div>, enabled: bool, danger: bool) -> Stateful<Div> {
        if !enabled {
            return button
                .bg(self.secondary)
                .text_color(self.muted)
                .hover(|style| style.bg(self.secondary).text_color(self.muted))
                .cursor_default()
                .tab_stop(false);
        }
        let (fill, hover, text) = if danger {
            (rgb(0xd02b3d).into(), rgb(0xb61f33).into(), white())
        } else {
            let (fill, hover) = self.accent_fills();
            (fill, hover, self.bg)
        };
        button
            .bg(fill)
            .text_color(text)
            .hover(|s| s.bg(hover).text_color(text))
            .focus_visible(|s| {
                s.bg(hover).text_color(text).shadow(vec![
                    BoxShadow::new(px(0.), px(0.), text.opacity(0.8))
                        .spread_radius(EDGE_WIDTH)
                        .inset(),
                ])
            })
    }

    pub fn control(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        animate_control(
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .tab_index(0)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .rounded(px(9.))
                .cursor_pointer()
                .text_size(px(13.))
                .line_height(px(20.))
                .focus_visible(|style| style.bg(self.active).text_color(self.ink)),
        )
    }

    pub fn frame(self, lang: Language, hide: bool, cx: &Context<crate::Resona>) -> Div {
        self.frame_buttons(
            lang,
            hide,
            cx.listener(|app, _, win, cx| {
                if app.request_close(win, cx) {
                    win.remove_window()
                }
            }),
        )
    }

    pub(crate) fn frame_buttons(
        self,
        lang: Language,
        hide: bool,
        close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let close_label = if hide {
            lang.t("Закрыть окно", "Close window")
        } else {
            lang.t("Выйти из Resona", "Quit Resona")
        };
        div()
            .flex()
            .gap(px(3.))
            .ml(px(5.))
            .child(
                self.icon_button("minimize", lang.t("Свернуть", "Minimize"))
                    .size(WINDOW_CONTROL)
                    .child(icon(include_bytes!("../art/Minus.svg"), 14.).text_color(self.muted))
                    .on_click(|_, win, _| win.minimize_window()),
            )
            .child(WindowSizeButton(self, lang))
            .child(
                self.control("close", close_label)
                    .tooltip(crate::appearance::hint(close_label, self))
                    .size(WINDOW_CONTROL)
                    .hover(|s| s.bg(rgb(0xbc303e)).text_color(white()))
                    .text_color(self.muted)
                    .child(icon(include_bytes!("../art/X.svg"), 14.))
                    .on_click(close),
            )
    }

    pub fn mark(self, setup: bool) -> Div {
        #[cfg(feature = "test-channel")]
        let tile = Blueprint;
        #[cfg(not(feature = "test-channel"))]
        let tile = div()
            .size(px(22.))
            .flex_none()
            .bg(self.ink)
            .rounded(px(7.))
            .child(icon(include_bytes!("../art/Mark.svg"), 22.).text_color(self.bg));
        div()
            .flex()
            .items_center()
            .gap(px(if setup { 7. } else { 5. }))
            .child(tile)
            .text_size(px(if setup { 16. } else { 14. }))
            .font_weight(if setup {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .child("Resona")
    }
}

// Query the live window while rendering. Double-clicking the title, snapping
// and system keyboard shortcuts can change its state without using the button.
#[derive(IntoElement)]
struct WindowSizeButton(Palette, Language);

impl RenderOnce for WindowSizeButton {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        let Self(p, lang) = self;
        let (label, art) = if win.is_maximized() {
            (
                lang.t("Восстановить", "Restore"),
                include_bytes!("../art/WindowRestore.svg").as_slice(),
            )
        } else {
            (
                lang.t("Развернуть", "Maximize"),
                include_bytes!("../art/WindowMaximize.svg").as_slice(),
            )
        };
        p.icon_button("zoom", label)
            .size(WINDOW_CONTROL)
            .child(icon(art, 14.).text_color(p.muted))
            .on_click(|_, win, _| {
                #[cfg(windows)]
                resona_platform::toggle_maximize(win);
                #[cfg(not(windows))]
                win.zoom_window();
            })
    }
}

pub(crate) fn animate_control(element: Stateful<Div>) -> Stateful<Div> {
    #[cfg(feature = "dock-filter")]
    let element = {
        let mut element = element;
        element.interactivity().resona_transition =
            !resona_platform::preferences::current().reduce_motion;
        element
    };
    element
}

// A constant-color gradient carries the radius to the staged GPU backends.
// The ordinary GPUI renderer paints the same two stops as a flat fill.
pub(crate) fn backdrop(radius: f32, tint: Hsla) -> Background {
    linear_gradient(
        1024. + radius,
        linear_color_stop(tint, 0.),
        linear_color_stop(tint, 1.),
    )
}

pub fn icon(bytes: &'static [u8], side: f32) -> Svg {
    with_icon_svg(bytes, |data| svg().data(data).size(px(side)).flex_none())
}

pub(crate) fn tabular_numbers() -> FontFeatures {
    static FEATURES: std::sync::LazyLock<FontFeatures> =
        std::sync::LazyLock::new(|| FontFeatures(vec![("tnum".into(), 1)].into()));
    FEATURES.clone()
}
// Windows dispatches HTCAPTION for GPUI drag areas, including the native
// double click, snap and cross-monitor move loop. AppKit needs the live event.
pub fn move_area(element: Div) -> Div {
    #[cfg(windows)]
    {
        element.window_control_area(WindowControlArea::Drag)
    }
    #[cfg(not(windows))]
    {
        element.on_mouse_down(MouseButton::Left, |_, win, _| win.start_window_move())
    }
}

pub fn drag() -> Div {
    let area = div().flex_1().h_full();
    #[cfg(windows)]
    {
        move_area(area)
    }
    #[cfg(not(windows))]
    {
        area.on_mouse_down(MouseButton::Left, |event, win, _| {
            if event.click_count == 2 {
                win.zoom_window()
            } else {
                win.start_window_move()
            }
        })
    }
}

fn circle(color: Hsla, rotation: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, win, _| {
            for half in [0., 1.] {
                let mut path = PathBuilder::stroke(px(1.5));
                for step in 0..=24 {
                    let angle =
                        std::f32::consts::PI * (rotation * 2. + half - 0.5 + step as f32 / 24.);
                    let p = bounds.center() + point(px(5.75 * angle.cos()), px(5.75 * angle.sin()));
                    if step == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                if let Ok(path) = path.build() {
                    win.paint_path(path, color.opacity(if half == 0. { 1. } else { 0.2 }));
                }
            }
        },
    )
    .size(px(13.))
    .flex_none()
}

pub(crate) fn spinner(color: Hsla) -> AnyElement {
    if resona_platform::preferences::current().reduce_motion {
        return circle(color, 0.).into_any_element();
    }
    div()
        .size(px(13.))
        .flex_none()
        .with_animation(
            "processing-indicator",
            Animation::new(std::time::Duration::from_millis(800)).repeat(),
            move |el, progress| el.child(circle(color, progress)),
        )
        .into_any_element()
}
