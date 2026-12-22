//! Immediate appearance changes and the feature portion of the settings draft.
//! Keep section IDs separate from the boolean keys used to show them.
mod controls;
#[cfg(all(
    debug_assertions,
    not(test),
    feature = "gpu-probe",
    feature = "dock-filter",
    feature = "test-channel",
    not(feature = "installed")
))]
pub(crate) mod theme_probe;
#[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
pub(crate) use controls::HINT_FRAME;
pub(crate) use controls::{PickerHost, hint};
mod sections;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use tests::exercise;

use crate::{
    Page, Profile, Resona,
    settings::{ACTION_HEIGHT, GROUP_GAP, settings_stack},
    style::{Language, Palette, icon},
};
use gpui::{prelude::*, *};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Picker {
    Setup,
    Language,
    Theme,
    Close,
    NotificationTime,
    Distance,
    Repulsion,
}

#[cfg(test)]
type ObservedRows =
    std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<&'static str, Vec<Bounds<Pixels>>>>>;

#[derive(Default)]
pub(crate) struct Appearance {
    menu: Option<Picker>,
    picker_focus: [std::cell::OnceCell<[FocusHandle; 4]>; 7],
    segment_focus:
        std::cell::RefCell<std::collections::BTreeMap<&'static str, std::rc::Rc<[FocusHandle]>>>,
    search: Option<(Picker, std::time::Instant, String)>,
    changes: Map<String, Value>,
    #[cfg(test)]
    rows: ObservedRows,
}

pub(crate) struct Segments<'a> {
    id: &'static str,
    palette: Palette,
    selected: usize,
    focus: std::rc::Rc<[FocusHandle]>,
    cx: &'a Context<'a, Resona>,
    pub locked: bool,
}

impl Resona {
    pub(crate) fn segments<'a>(
        &self,
        id: &'static str,
        count: usize,
        selected: usize,
        cx: &'a Context<'a, Self>,
    ) -> Segments<'a> {
        let mut handles = self.appearance.segment_focus.borrow_mut();
        let focus = handles.entry(id).or_default();
        if focus.len() != count {
            *focus = (0..count).map(|_| cx.focus_handle()).collect();
        }
        Segments {
            id,
            palette: self.palette,
            selected,
            focus: focus.clone(),
            cx,
            locked: false,
        }
    }
}

impl Segments<'_> {
    pub(crate) fn row(&self, radius: f32) -> Div {
        self.palette
            .segments(self.id, self.focus.len(), self.selected, radius)
    }

    pub(crate) fn button(
        &self,
        index: usize,
        label: &'static str,
        choose: impl Fn(&mut Resona, usize, &mut Context<Resona>) + Copy + 'static,
    ) -> Stateful<Div> {
        let selected = index == self.selected;
        let button = self.palette.segment((self.id, index), label, selected);
        if self.locked {
            return button.opacity(0.7).cursor_default().tab_stop(false);
        }
        let focus = self.focus.clone();
        button
            .track_focus(&focus[index].clone().tab_index(0).tab_stop(selected))
            .on_click(
                self.cx
                    .listener(move |app, _, _, cx| choose(app, index, cx)),
            )
            .on_key_down(self.cx.listener(move |app, event: &KeyDownEvent, win, cx| {
                let key = &event.keystroke;
                if key.modifiers.alt || key.modifiers.platform || key.modifiers.control {
                    return;
                }
                let count = focus.len();
                let next = match key.key.as_str() {
                    "left" => (index + count - 1) % count,
                    "right" => (index + 1) % count,
                    "home" => 0,
                    "end" => count - 1,
                    _ => return,
                };
                cx.stop_propagation();
                choose(app, next, cx);
                win.focus(&focus[next], cx);
            }))
    }
}
impl Appearance {
    pub(crate) fn dirty(&self) -> bool {
        !self.changes.is_empty()
    }
    pub(crate) fn extend_patch(&self, patch: &mut Map<String, Value>) {
        patch.extend(self.changes.clone());
    }
    pub(crate) fn reset(&mut self) {
        self.menu = None;
        self.search = None;
        self.changes.clear();
    }
    pub(crate) fn leave_settings(&mut self, graph_options: bool) {
        if graph_options && matches!(self.menu, Some(Picker::Distance | Picker::Repulsion)) {
            self.changes.clear();
        } else {
            self.reset();
        }
    }

    // Only changed keys are staged. Concurrent settings edits to other fields
    // therefore stay visible and are never overwritten by Save.
    fn stage(&mut self, prefs: &Value, key: &str, value: Value) {
        let saved = if key == "sectionOrder" {
            sections::order(prefs.get(key))
        } else {
            Value::Bool(prefs[key].as_bool().unwrap_or(key != "showObjects"))
        };
        if saved == value {
            self.changes.remove(key);
        } else {
            self.changes.insert(key.into(), value);
        }
    }

    fn enabled(&self, key: &str, prefs: &Value) -> bool {
        self.changes
            .get(key)
            .unwrap_or(&prefs[key])
            .as_bool()
            .unwrap_or(key != "showObjects")
    }
    pub(crate) fn observe(&self, _id: &'static str, row: Div) -> Div {
        #[cfg(test)]
        {
            let rows = self.rows.clone();
            row.on_children_prepainted(move |children, _, _| {
                rows.borrow_mut().insert(_id, children.to_vec());
            })
        }
        #[cfg(not(test))]
        {
            row
        }
    }

    #[cfg(test)]
    pub(crate) fn bounds_recorder(&self, id: &'static str) -> impl Fn(&[Bounds<Pixels>]) + use<> {
        let rows = self.rows.clone();
        move |bounds| {
            rows.borrow_mut().insert(id, bounds.to_vec());
        }
    }
}

struct Accent {
    id: &'static str,
    ru: &'static str,
    en: &'static str,
    tone: u32,
    light: u32,
    dark: u32,
}
const ACCENTS: [Accent; 6] = [
    Accent {
        id: "green",
        ru: "Зелёный",
        en: "Green",
        tone: 0x13d477,
        light: 0x00733e,
        dark: 0x44ea98,
    },
    Accent {
        id: "blue",
        ru: "Синий",
        en: "Blue",
        tone: 0x1685ff,
        light: 0x005ed4,
        dark: 0x72b7ff,
    },
    Accent {
        id: "pink",
        ru: "Розовый",
        en: "Pink",
        tone: 0xff3888,
        light: 0xc20b5c,
        dark: 0xff82b7,
    },
    Accent {
        id: "purple",
        ru: "Фиолетовый",
        en: "Purple",
        tone: 0x9354ff,
        light: 0x6931d4,
        dark: 0xc09dff,
    },
    Accent {
        id: "orange",
        ru: "Оранжевый",
        en: "Orange",
        tone: 0xff931f,
        light: 0x9a4300,
        dark: 0xffb66c,
    },
    Accent {
        id: "red",
        ru: "Красный",
        en: "Red",
        tone: 0xff6263,
        light: 0xb72134,
        dark: 0xff9897,
    },
];
fn accent(prefs: &Value) -> &'static Accent {
    // Keep an explicit choice (including legacy aliases). A missing or
    // unusable preference has the same green default as a new profile.
    let id = match prefs["accent"].as_str() {
        Some("yellow") => "orange",
        Some("lime") => "green",
        Some(value) => value,
        None => "green",
    };
    ACCENTS
        .iter()
        .find(|color| color.id == id)
        .unwrap_or(&ACCENTS[0])
}

pub(crate) fn accent_tone(prefs: &Value) -> u32 {
    accent(prefs).tone
}

pub(crate) fn palette(profile: &Profile, appearance: WindowAppearance) -> Palette {
    let dark = profile.is_dark(appearance);
    let color = accent(profile.library.settings());
    let mut p = Palette::new(dark);
    p.accent = rgb(if dark { color.dark } else { color.light }).into();
    p
}

impl Resona {
    pub(crate) fn escape_appearance(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.appearance.menu.take().is_some();
        if was_open {
            cx.notify();
        }
        was_open
    }
    pub(crate) fn display_group(&self) -> Div {
        let p = self.palette;
        let light = p.ink.l < 0.5;
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .rounded(px(18.))
            .p(px(12.))
            .bg(p.ink.opacity(if light { 0.026 } else { 0.06 }))
            .shadow(vec![p.hairline()])
    }
    pub(crate) fn close_picker(&self, label: &'static str, cx: &Context<Self>) -> Div {
        self.picker(Picker::Close, label, cx)
    }
    fn display_row(&self, id: &'static str, label: &'static str, control: impl IntoElement) -> Div {
        self.appearance.observe(
            id,
            div()
                .flex()
                .items_center()
                .min_h(px(ACTION_HEIGHT))
                .gap(px(GROUP_GAP))
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .child(control),
        )
    }
    pub(crate) fn appearance_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let language = l.t("Язык интерфейса", "Interface language");
        let theme = l.t("Тема", "Theme");
        let colors = l.t("Цвет акцента", "Accent color");
        let glass = l.t("Полупрозрачность", "Translucency");
        let prefs = self.profile.library.settings();
        settings_stack()
            .w_full()
            .child(self.settings_section(l.t("Язык", "Language"), None).child(
                self.display_group().child(self.display_row(
                    "language",
                    language,
                    self.picker(Picker::Language, language, cx),
                )),
            ))
            .child(
                self.settings_section(l.t("Внешний вид", "Appearance"), None)
                    .child(
                        self.display_group()
                            .child(self.display_row(
                                "theme",
                                theme,
                                self.picker(Picker::Theme, theme, cx),
                            ))
                            .child(self.display_row("accent", colors, self.swatches(colors, cx)))
                            .child(self.display_row(
                                "glass",
                                glass,
                                self.display_switch(
                                    "glass",
                                    glass,
                                    prefs["glass"] == true,
                                    false,
                                    cx,
                                ),
                            )),
                    ),
            )
    }
    pub(crate) fn beta_badge(&self, id: &'static str) -> Stateful<Div> {
        let prefs = self.profile.library.settings();
        let l = self.lang;
        let text = l.t("Бета", "Beta");
        let hint = l.t(
            "Функция проходит тестирование. Возможны ошибки.",
            "This feature is in testing and may have bugs.",
        );
        let tone = Hsla::from(rgb(accent(prefs).tone));
        div()
            .id(id)
            .tab_index(0)
            .aria_label(text)
            .aria_description(hint)
            .h(px(22.))
            .w(px(38.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .font_weight(FontWeight::NORMAL)
            .text_color(self.palette.ink)
            .text_size(px(12.))
            .line_height(px(18.))
            .bg(tone.opacity(0.15))
            .focus_visible(move |s| s.bg(tone.opacity(0.32)).border_1().border_color(tone))
            .tooltip(controls::hint(hint, self.palette))
            .child(text)
    }
}
