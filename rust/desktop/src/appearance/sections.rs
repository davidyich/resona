use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Section {
    id: &'static str,
    flag: Option<&'static str>,
}
const SECTIONS: [Section; 6] = [
    Section {
        id: "all",
        flag: None,
    },
    Section {
        id: "dictation",
        flag: Some("showDictations"),
    },
    Section {
        id: "calendar",
        flag: Some("showCalendar"),
    },
    Section {
        id: "tasks",
        flag: Some("showTasks"),
    },
    Section {
        id: "objects",
        flag: Some("showObjects"),
    },
    Section {
        id: "vocabulary",
        flag: Some("showVocabulary"),
    },
];

impl Section {
    fn page(self) -> Page {
        match self.id {
            "all" => Page::Library,
            "dictation" => Page::Dictations,
            "calendar" => Page::Calendar,
            "tasks" => Page::Tasks,
            "objects" => Page::Objects,
            "vocabulary" => Page::Dictionary,
            _ => unreachable!(),
        }
    }
    fn labels(self, l: Language) -> (&'static str, &'static str) {
        match self.id {
            "all" => (
                l.t("Все записи", "All recordings"),
                l.t("Встречи и голосовые заметки", "Meetings and voice notes"),
            ),
            "dictation" => (
                l.t("Диктовки", "Dictations"),
                l.t(
                    "Горячие клавиши работают и без вкладки.",
                    "Shortcuts work even when hidden.",
                ),
            ),
            "calendar" => (
                l.t("Календарь", "Calendar"),
                l.t(
                    "Записи и события на шкале дня или недели.",
                    "Recordings and events on a daily or weekly timeline.",
                ),
            ),
            "tasks" => (
                l.t("Задачи", "Tasks"),
                l.t(
                    "Ручные задачи и поручения из записей.",
                    "Add tasks yourself or extract action items from recordings with AI analysis.",
                ),
            ),
            "objects" => (
                l.t("Расширенные объекты", "Advanced objects"),
                l.t(
                    "Люди, проекты, термины, факты, свои типы и связи между ними.",
                    "People, projects, terms, facts, custom types, and their relationships.",
                ),
            ),
            "vocabulary" => (
                l.t("Словарь", "Dictionary"),
                l.t(
                    "Написание имён и терминов.",
                    "Preferred spelling for names and terms.",
                ),
            ),
            _ => unreachable!(),
        }
    }
}

fn sequence(value: Option<&Value>) -> Vec<Section> {
    let Some(order) = value
        .and_then(Value::as_array)
        .filter(|a| a.len() == SECTIONS.len())
    else {
        return SECTIONS.to_vec();
    };
    let mut result = Vec::with_capacity(SECTIONS.len());
    for id in order {
        let Some(section) = SECTIONS.iter().find(|s| id == s.id && !result.contains(*s)) else {
            return SECTIONS.to_vec();
        };
        result.push(*section);
    }
    result
}
fn serialized(sections: impl IntoIterator<Item = Section>) -> Value {
    Value::Array(sections.into_iter().map(|s| s.id.into()).collect())
}
pub(super) fn order(value: Option<&Value>) -> Value {
    serialized(sequence(value))
}

impl Appearance {
    fn sections(&self, prefs: &Value) -> Vec<Section> {
        sequence(
            self.changes
                .get("sectionOrder")
                .or(prefs.get("sectionOrder")),
        )
    }
    fn shown(&self, section: Section, prefs: &Value) -> bool {
        section.flag.is_none_or(|key| self.enabled(key, prefs))
    }
    fn reorder(&mut self, from: Section, to: usize, prefs: &Value) {
        let slots = self.sections(prefs);
        let mut visible: Vec<_> = slots
            .iter()
            .copied()
            .filter(|s| self.shown(*s, prefs))
            .collect();
        let Some(index) = visible.iter().position(|s| *s == from) else {
            return;
        };
        if index == to || to >= visible.len() {
            return;
        }
        visible.remove(index);
        visible.insert(to, from);
        let mut next = visible.into_iter();
        // Keep the hidden slots in place, even when crossing several of them.
        let result = serialized(slots.into_iter().map(|s| {
            if self.shown(s, prefs) {
                next.next().unwrap()
            } else {
                s
            }
        }));
        self.stage(prefs, "sectionOrder", result);
    }
    pub(super) fn only_recordings(&mut self, prefs: &Value) {
        for key in SECTIONS.into_iter().filter_map(|s| s.flag) {
            self.stage(prefs, key, false.into());
        }
    }
}

struct DragSection(&'static str, Palette);
impl Render for DragSection {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .font_family(crate::style::FONT)
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .p(px(12.))
            .rounded(px(12.))
            .bg(self.1.card)
            .text_color(self.1.ink)
            .shadow(self.1.floating_shadow())
            .child(self.0)
    }
}

fn description(title: &'static str, caption: &'static str, p: Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(p.muted)
                .child(caption),
        )
}

impl Resona {
    pub(crate) fn visible_pages(&self) -> Vec<Page> {
        let prefs = self.profile.library.settings();
        let saved = Appearance::default();
        saved
            .sections(prefs)
            .into_iter()
            .filter(|s| saved.shown(*s, prefs))
            .map(Section::page)
            .collect()
    }
    fn move_section(&mut self, section: Section, to: usize, cx: &mut Context<Self>) {
        self.appearance
            .reorder(section, to, self.profile.library.settings());
        cx.notify();
    }
    fn section_row(
        &self,
        section: Section,
        position: Option<usize>,
        movable: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let l = self.lang;
        let p = self.palette;
        let (title, caption) = section.labels(l);
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(ACTION_HEIGHT))
            .rounded(px(9.));
        if movable && let Some(index) = position {
            let label = l.t("Изменить порядок", "Reorder");
            let hint = l.t(
                "Перетащите или используйте стрелки вверх и вниз.",
                "Drag or use the up and down arrow keys.",
            );
            row = row.child(
                p.button(("move-section", index), format!("{label} · {title}"))
                    .w(px(24.))
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .cursor_grab()
                    .aria_description(hint)
                    .tooltip(controls::hint(hint, p))
                    .child(
                        icon(include_bytes!("../../art/GripVertical.svg"), 16.).text_color(p.muted),
                    )
                    .on_key_down(cx.listener(move |app, key: &KeyDownEvent, _, cx| {
                        let target = match key.keystroke.key.as_str() {
                            "up" => index.saturating_sub(1),
                            "down" => index + 1,
                            _ => return,
                        };
                        cx.stop_propagation();
                        app.move_section(section, target, cx);
                    }))
                    .on_drag(section, move |_, _, _, cx| {
                        cx.new(|_| DragSection(title, p))
                    }),
            );
        }
        let info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title)
                    .when(section.id == "objects", |d| {
                        d.child(self.beta_badge("settings-beta"))
                    }),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(p.muted)
                    .child(caption),
            );
        row = row.child(info);
        row = if let Some(flag) = section.flag {
            row.child(self.display_switch(flag, title, position.is_some(), true, cx))
        } else {
            let label = l.t("Всегда в меню", "Always visible");
            row.child(
                div()
                    .id("recordings-visible")
                    .aria_label(label)
                    .w(px(42.))
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .tooltip(controls::hint(label, p)),
            )
        };
        let row = self.appearance.observe(section.id, row).id(section.id);
        if let Some(index) = position {
            row.drag_over::<Section>(move |d, _, _, _| d.bg(p.accent.opacity(0.13)))
                .on_drop(cx.listener(move |app, source: &Section, _, cx| {
                    app.move_section(*source, index, cx)
                }))
        } else {
            row
        }
    }
    pub(crate) fn sections_saved(&mut self) {
        if !self.appearance.dirty() {
            return;
        }
        self.appearance.reset();
        let prefs = self.profile.library.settings();
        if prefs["meetingsEnabled"] == false {
            self.recording_note = true;
        }
        if prefs["voiceNotesEnabled"] == false {
            self.recording_note = false;
        }
    }

    pub(crate) fn section_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let prefs = self.profile.library.settings();
        let (shown, hidden): (Vec<_>, Vec<_>) = self
            .appearance
            .sections(prefs)
            .into_iter()
            .partition(|s| self.appearance.shown(*s, prefs));
        let movable = shown.len() > 1;
        let mut body = settings_stack()
            .w_full()
            .child(
                self.settings_section(l.t("Режимы записи", "Recording modes"), None)
                    .child(
                        self.display_group().children(
                            [
                                (
                                    "meetingsEnabled",
                                    l.t("Запись встреч", "Record meetings"),
                                    l.t("Микрофон и звук приложений.", "Microphone and app audio."),
                                ),
                                (
                                    "voiceNotesEnabled",
                                    l.t("Голосовые заметки", "Voice notes"),
                                    l.t(
                                        "Запись только с микрофона.",
                                        "Record from the microphone.",
                                    ),
                                ),
                            ]
                            .map(|(key, title, caption)| {
                                let enabled = self.appearance.enabled(key, prefs);
                                self.appearance.observe(
                                    key,
                                    div()
                                        .flex()
                                        .gap(px(12.))
                                        .items_center()
                                        .pr(px(5.))
                                        .child(description(title, caption, p))
                                        .child(self.display_switch(key, title, enabled, true, cx)),
                                )
                            }),
                        ),
                    ),
            )
            .child(
                self.settings_section(
                    l.t("В боковом меню", "In the sidebar"),
                    movable.then_some(l.t(
                        "Перетащите, чтобы изменить порядок.",
                        "Drag the handles to reorder sections.",
                    )),
                )
                .child(
                    self.display_group().pr(px(19.)).children(
                        shown
                            .into_iter()
                            .enumerate()
                            .map(|(i, s)| self.section_row(s, Some(i), movable, cx)),
                    ),
                ),
            );
        if !hidden.is_empty() {
            body = body.child(
                self.settings_section(l.t("Скрытые разделы", "Hidden sections"), None)
                    .child(
                        self.display_group().pr(px(19.)).children(
                            hidden
                                .into_iter()
                                .map(|s| self.section_row(s, None, false, cx)),
                        ),
                    ),
            );
        }
        if prefs["showObjects"] == true {
            let customize = l.t("Настроить", "Customize");
            let button = p
                .secondary_button("customize-objects", customize)
                .flex_none()
                .h(px(ACTION_HEIGHT))
                .px(px(12.))
                .child(customize)
                .on_click(cx.listener(|app, _, _, cx| app.manage_object_types(cx)));
            body = body.child(self.display_group().child(self.display_row(
                "object-types",
                l.t("Типы объектов", "Object types"),
                button,
            )));
        }
        let only = l.t("Оставить только записи", "Show recordings only");
        body=body.child(div().flex().flex_wrap().items_center().gap(px(12.))
            .child(div().flex_1().min_w(px(210.)).text_size(px(13.)).text_color(p.muted)
                .child(l.t("Скрытые задачи и объекты остаются в библиотеке. ИИ пропустит их при анализе.","Hidden tasks and objects stay in your library. AI skips them during analysis.")))
            .when(movable,|d|d.child(p.secondary_button("only-recordings",only).h(px(ACTION_HEIGHT)).px(px(12.))
                .child(only).on_click(cx.listener(|app,_,_,cx|{
                    app.appearance.only_recordings(app.profile.library.settings());cx.notify();
                })))));
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, SECTIONS, accent, order, serialized};
    use serde_json::{Value, json};
    #[test]
    fn matches_ts_for_every_combination_and_both_section_orders() {
        let cases: Value = serde_json::from_str(include_str!("reference.json")).unwrap();
        assert_eq!(accent(&json!({})).id, "green");
        for pair in cases["accents"].as_array().unwrap() {
            let actual = accent(&json!({"accent":pair[0]})).id;
            // Electron used blue for invalid preferences. The Rust client
            // keeps the original six colors and aliases but defaults to green.
            if matches!(pair[0].as_str(), None | Some("" | "amber")) {
                assert_eq!(pair[1], "blue");
                assert_eq!(actual, "green");
            } else {
                assert_eq!(actual, pair[1]);
            }
        }
        for pair in cases["orders"].as_array().unwrap() {
            assert_eq!(order(Some(&pair[0])) == pair[0], pair[1]);
        }
        for example in cases["rows"].as_array().unwrap() {
            for (mask, expected) in example["rows"].as_array().unwrap().iter().enumerate() {
                let mut prefs = json!({"sectionOrder":example["sectionOrder"]});
                for (i, key) in example["keys"].as_array().unwrap().iter().enumerate() {
                    prefs[key.as_str().unwrap()] = (mask & (1 << i) != 0).into();
                }
                let display = Appearance::default();
                let actual = serialized(
                    display
                        .sections(&prefs)
                        .into_iter()
                        .filter(|s| display.shown(*s, &prefs)),
                );
                assert_eq!(&actual, expected);
            }
        }
    }

    #[test]
    fn reorder_preserves_hidden_slots_and_unsaved_visibility() {
        let mut prefs = json!({"showCalendar":false,"showObjects":false});
        let mut draft = Appearance::default();
        draft.reorder(SECTIONS[5], 0, &prefs);
        assert_eq!(
            serialized(draft.sections(&prefs)),
            json!([
                "vocabulary",
                "all",
                "calendar",
                "dictation",
                "objects",
                "tasks"
            ])
        );
        draft.stage(&prefs, "showCalendar", true.into());
        prefs["showObjects"] = true.into();
        assert!(draft.shown(SECTIONS[4], &prefs));
        assert!(draft.shown(SECTIONS[2], &prefs));
        draft.reset();
        assert!(!draft.dirty() && !draft.shown(SECTIONS[2], &prefs));
        draft.only_recordings(&prefs);
        assert_eq!(
            draft
                .sections(&prefs)
                .into_iter()
                .filter(|s| draft.shown(*s, &prefs))
                .collect::<Vec<_>>(),
            [SECTIONS[0]]
        );
        assert!(draft.changes.get("showCalendar").is_none());
    }
}
