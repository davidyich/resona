use crate::{
    Resona,
    dictionary::Dictionary,
    editor::{Editor, EditorEvent},
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

pub struct Vocabulary {
    add: Form,
    pub edit: Option<Form>,
}

pub struct Form {
    term: Entity<Editor>,
    aliases: Entity<Editor>,
    initial: Option<(usize, Value)>,
    invalid: bool,
}

fn variants(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    for line in text.split(['\r', '\n', '\u{2028}', '\u{2029}']) {
        let mut rest = line.trim_start();
        while !rest.is_empty() {
            if let Some(inner) = rest.strip_prefix('"') {
                let mut quotes = inner.match_indices('"').peekable();
                let mut closing = None;
                while let Some((pos, _)) = quotes.next() {
                    if quotes.next_if(|(next, _)| *next == pos + 1).is_some() {
                        continue;
                    }
                    let suffix = inner[pos + 1..].trim_start();
                    if suffix.is_empty() || suffix.starts_with(',') {
                        closing = Some((pos, suffix));
                    }
                    break;
                }
                if let Some((pos, suffix)) = closing {
                    let item = inner[..pos].replace("\"\"", "\"");
                    if !item.trim().is_empty() {
                        result.push(item.trim().to_owned());
                    }
                    rest = suffix.trim_start_matches(',').trim_start();
                    continue;
                }
            }
            let (item, next) = rest.split_once(',').unwrap_or((rest, ""));
            if !item.trim().is_empty() {
                result.push(item.trim().to_owned());
            }
            rest = next.trim_start();
        }
    }
    result
}

fn format_variants(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| {
            if s.contains(',') || s.trim().starts_with('"') {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Vocabulary {
    pub fn new(l: Language, win: &Window, cx: &mut Context<Resona>) -> Self {
        Self {
            add: Form::new(None, l, win, cx),
            edit: None,
        }
    }
    fn active(&mut self) -> &mut Form {
        self.edit.as_mut().unwrap_or(&mut self.add)
    }
}

impl Form {
    fn new(
        initial: Option<(usize, Value)>,
        l: Language,
        win: &Window,
        cx: &mut Context<Resona>,
    ) -> Self {
        let value = initial.as_ref().map(|(_, v)| v).unwrap_or(&Value::Null);
        let term = cx.new(|cx| {
            Editor::new(
                value["term"].as_str().unwrap_or_default().into(),
                "Figma".into(),
                false,
                cx,
            )
            .label(l.t("Написание", "Preferred spelling"))
        });
        let aliases = cx.new(|cx| {
            Editor::new(
                format_variants(&value["aliases"]),
                l.t("фигма, в фигме", "fig mah, fig ma").into(),
                true,
                cx,
            )
            .label(l.t("Варианты через запятую", "Comma-separated variants"))
        });
        for editor in [&term, &aliases] {
            cx.subscribe_in(editor, win, |app, _, event, win, cx| match event {
                EditorEvent::Submit => app.save_word(win, cx),
                EditorEvent::Escape => app.close_word(win, cx),
                EditorEvent::Change => {
                    app.vocabulary.active().invalid = false;
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            term,
            aliases,
            initial,
            invalid: false,
        }
    }
}

impl Resona {
    fn saved_words(&self) -> &[Value] {
        self.profile.library.settings()["vocabulary"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn close_word(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.vocabulary.edit = None;
        self.vocabulary.add.term.focus_handle(cx).focus(win, cx);
        cx.notify();
    }

    fn change_words(&mut self, next: Vec<Value>, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Err(e) = self
            .profile
            .library
            .update_settings(json!({"vocabulary":next}))
        {
            self.error = Some(e.to_string());
            cx.notify();
            return false;
        }
        self.close_word(win, cx);
        true
    }

    fn save_word(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.saved_words().to_vec();
        let form = self.vocabulary.active();
        let aliases = form.aliases.read(cx).value();
        let item = json!({"term":form.term.read(cx).value().trim(),"aliases":variants(aliases)});
        let adding = form.initial.is_none();
        if let Some((index, before)) = &form.initial {
            if next.get(*index) != Some(before) {
                self.error = Some(
                    self.lang
                        .t(
                            "Словарь изменился. Откройте слово заново.",
                            "Dictionary changed. Reopen this word.",
                        )
                        .into(),
                );
                cx.notify();
                return;
            }
            next[*index] = item;
        } else {
            next.push(item);
        }
        if aliases.encode_utf16().count() > 8192
            || Dictionary::parse(&Value::Array(next.clone())).is_none()
        {
            form.invalid = true;
            cx.notify();
            return;
        }
        if self.change_words(next, win, cx) && adding {
            for field in [&self.vocabulary.add.term, &self.vocabulary.add.aliases] {
                field.update(cx, |field, cx| field.set_value(String::new(), cx));
            }
        }
    }

    fn word_fields(&self, form: &Form, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let edit = form.initial.is_some();
        let full = !edit && self.saved_words().len() >= 300;
        let field = |label: &'static str, editor: &Entity<Editor>| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(4.))
                .when(!edit, |el| el.flex_1().flex_basis(px(130.)))
                .child(div().text_size(px(13.)).text_color(p.muted).child(label))
                .child(
                    div()
                        .w_full()
                        .h(px(34.))
                        .px(px(9.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(p.panel)
                        .hover(|s| s.bg(p.active))
                        .child(editor.clone()),
                )
        };
        let action = if edit {
            l.t("Применить", "Apply")
        } else {
            l.t("Добавить", "Add")
        };
        let submit = p
            .primary(p.control("save-word", action), !full)
            .h(px(34.))
            .px(px(14.))
            .when(!edit, |el| {
                el.child(icon(include_bytes!("../art/Plus.svg"), 16.))
            })
            .child(action)
            .when(!full, |el| {
                el.on_click(cx.listener(|app, _, win, cx| app.save_word(win, cx)))
            });
        let cancel = l.t("Отмена", "Cancel");
        let fields = div()
            .flex()
            .gap(px(8.))
            .when(edit, |el| el.flex_col())
            .when(!edit, |el| el.items_end())
            .child(field(l.t("Написание", "Preferred spelling"), &form.term))
            .child(
                field(
                    l.t("Варианты через запятую", "Comma-separated variants"),
                    &form.aliases,
                )
                .when(!edit, |el| el.flex_grow(2.)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .when(edit, |el| {
                        el.child(
                            p.button("cancel-word", cancel)
                                .h(px(34.))
                                .px(px(14.))
                                .bg(p.panel)
                                .child(cancel)
                                .on_click(cx.listener(|app, _, win, cx| app.close_word(win, cx))),
                        )
                    })
                    .child(submit),
            );
        div().child(fields).when(form.invalid||full,|el|el.child(div().id("word-error").role(Role::Alert)
            .text_size(px(13.)).mt(px(8.)).text_color(rgb(0xd23a45)).child(if full{
                l.t("В словаре уже 300 слов.","The dictionary already contains 300 words.")
            }else{
                l.t("Укажите написание и от 1 до 20 уникальных вариантов длиной до 120 знаков. Варианты не должны повторяться в словаре.",
                    "Enter a spelling and 1 to 20 variants of up to 120 characters. Each variant must be unique in the dictionary.")
            })))
    }

    pub fn word_dialog(&self, form: &Form, cx: &Context<Self>) -> Div {
        let title = self.lang.t("Изменить слово", "Edit word");
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(self.palette.scrim())
            .map(crate::motion::shade)
            .child(
                self.palette.enter(
                    "word-enter",
                    div()
                        .id("edit-word-dialog")
                        .role(Role::Dialog)
                        .aria_label(title)
                        .w(px(420.))
                        .bg(self.palette.card)
                        .p(px(20.))
                        .rounded(px(18.))
                        .shadow(self.palette.floating_shadow())
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .mb(px(14.))
                                .child(title),
                        )
                        .child(self.word_fields(form, cx))
                        .on_mouse_down_out(cx.listener(|app, _, win, cx| app.close_word(win, cx))),
                    200,
                ),
            )
    }

    pub fn words(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let items = self.saved_words();
        div()
            .px(relative(0.05))
            .pt(px(16.))
            .pb(px(100.))
            .child(self.word_fields(&self.vocabulary.add, cx))
            .child(
                div()
                    .mt(px(18.))
                    .mb(px(8.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(l.t("Сохранённые слова", "Saved words")),
            )
            .when(items.is_empty(), |el| {
                el.child(
                    div()
                        .text_color(p.muted)
                        .child(l.t("В словаре пока нет слов.", "The dictionary is empty.")),
                )
            })
            .children(items.iter().enumerate().map(|(i, item)| {
                let term = item["term"].as_str().unwrap_or_default().to_owned();
                let list = item["aliases"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" · ");
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .py(px(6.))
                    .px(px(8.))
                    .rounded(px(12.))
                    .hover(|s| s.bg(p.active))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(term.clone()))
                            .child(div().text_color(p.muted).text_size(px(13.)).child(list)),
                    )
                    .child(
                        p.button(
                            ("edit-word", i),
                            format!("{} {term}", l.t("Изменить", "Edit")),
                        )
                        .size(px(34.))
                        .child(icon(include_bytes!("../art/Pencil.svg"), 16.).text_color(p.muted))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if let Some(value) = app.saved_words().get(i) {
                                let form = Form::new(Some((i, value.clone())), app.lang, win, cx);
                                form.term.focus_handle(cx).focus(win, cx);
                                app.vocabulary.edit = Some(form);
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        p.button(
                            ("remove-word", i),
                            format!("{} {term}", l.t("Удалить", "Remove")),
                        )
                        .size(px(34.))
                        .child(icon(include_bytes!("../art/Trash2.svg"), 16.).text_color(p.muted))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            let mut next = app.saved_words().to_vec();
                            if i < next.len() {
                                next.remove(i);
                                app.change_words(next, win, cx);
                            }
                        })),
                    )
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{format_variants, json, variants};
    #[test]
    fn legacy_alias_editor_roundtrip() {
        let value = json!(["foo, bar", "say \"hi\", yes", "\"word\"", "фигма"]);
        assert_eq!(json!(variants(&format_variants(&value))), value);
        assert_eq!(
            variants(" fig ma,\r\n , фигма \u{2028} \"a, b\" "),
            ["fig ma", "фигма", "a, b"]
        );
    }
}
