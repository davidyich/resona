use super::validate_event_tags;
use crate::{
    Resona,
    calendar::spaces::{clean_tag, unique_tags},
    editor::{Editor, EditorEvent},
    style::{Language, icon},
};
use gpui::{prelude::*, *};

pub(super) struct TagDraft {
    selected: Vec<String>,
    field: Entity<Editor>,
}

impl TagDraft {
    pub(super) fn new(
        selected: Vec<String>,
        l: Language,
        win: &Window,
        cx: &mut Context<Resona>,
    ) -> Self {
        let label = l.t("Добавить тег", "Add tag");
        let field = cx.new(|cx| Editor::new(String::new(), label.into(), false, cx));
        cx.subscribe_in(&field, win, |app, field, event, win, cx| {
            let Some(edit) = &mut app.calendar.editor else {
                return;
            };
            let draft = &mut edit.current_mut().tags;
            if &draft.field != field {
                return;
            }
            match event {
                EditorEvent::Submit => {
                    edit.error = draft.add(None, app.lang, cx).err().map(str::to_owned);
                }
                EditorEvent::Escape if !draft.field.read(cx).value().is_empty() => {
                    draft
                        .field
                        .update(cx, |field, cx| field.set_value(String::new(), cx));
                    edit.error = None;
                }
                EditorEvent::Escape => {
                    app.cancel_calendar_event(win, cx);
                }
                EditorEvent::Change => edit.error = None,
            }
            cx.notify();
        })
        .detach();
        Self { selected, field }
    }

    pub(super) fn value(&self, cx: &App) -> Vec<String> {
        unique_tags(
            self.selected
                .iter()
                .map(String::as_str)
                .chain(self.field.read(cx).value().split([',', '\n'])),
        )
    }

    fn add(
        &mut self,
        suggestion: Option<&str>,
        l: Language,
        cx: &mut Context<Resona>,
    ) -> Result<(), &'static str> {
        let next = if let Some(tag) = suggestion {
            let query = self.field.read(cx).value();
            let prefix = query
                .rsplit_once([',', '\n'])
                .map_or("", |(prefix, _)| prefix);
            unique_tags(
                self.selected
                    .iter()
                    .map(String::as_str)
                    .chain(prefix.split([',', '\n']))
                    .chain([tag]),
            )
        } else {
            self.value(cx)
        };
        validate_event_tags(&next, l)?;
        self.selected = next;
        self.field
            .update(cx, |field, cx| field.set_value(String::new(), cx));
        Ok(())
    }
}

impl Resona {
    pub(super) fn calendar_tag_field(
        &self,
        draft: &TagDraft,
        known: &[String],
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let add = l.t("Добавить тег", "Add tag");
        let query = draft.field.read(cx).value();
        let can_add = query
            .split([',', '\n'])
            .any(|tag| !clean_tag(tag).is_empty());
        let mut row = div().flex().flex_wrap().items_center().gap(px(5.));
        for (i, tag) in draft.selected.iter().enumerate() {
            let label = format!("{} {tag}", l.t("Удалить тег", "Remove tag"));
            row = row.child(
                p.setting_button(("event-remove-tag", i), label.clone())
                    .h(px(36.))
                    .max_w(px(210.))
                    .min_w_0()
                    .px(px(9.))
                    .bg(p.active)
                    .tooltip(crate::appearance::hint(label, p))
                    .child(div().min_w_0().truncate().child(tag.clone()))
                    .child(icon(include_bytes!("../../../art/X.svg"), 12.).flex_none())
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(edit) = &mut app.calendar.editor {
                            let draft = &mut edit.current_mut().tags;
                            if i < draft.selected.len() {
                                draft.selected.remove(i);
                            }
                            draft.field.focus_handle(cx).focus(win, cx);
                            edit.error = None;
                            cx.notify();
                        }
                    })),
            );
        }
        row = row.child(
            div()
                .flex()
                .flex_1()
                .min_w(px(140.))
                .gap(px(5.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(9.))
                        .bg(p.active)
                        .child(draft.field.clone()),
                )
                .child(
                    p.setting_button("event-add-tag", add)
                        .size(px(36.))
                        .flex_none()
                        .bg(p.active)
                        .when(!can_add, |d| {
                            d.opacity(0.5).tab_stop(false).cursor_default()
                        })
                        .child(icon(include_bytes!("../../../art/Plus.svg"), 15.))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if can_add && let Some(edit) = &mut app.calendar.editor {
                                let draft = &mut edit.current_mut().tags;
                                let error = draft.add(None, app.lang, cx).err().map(str::to_owned);
                                draft.field.focus_handle(cx).focus(win, cx);
                                edit.error = error;
                                cx.notify();
                            }
                        })),
                ),
        );
        let key = clean_tag(query.rsplit([',', '\n']).next().unwrap_or_default()).to_lowercase();
        let suggestions: Vec<_> = known
            .iter()
            .filter(|tag| {
                let tag = tag.to_lowercase();
                tag.contains(&key) && !draft.selected.iter().any(|s| s.to_lowercase() == tag)
            })
            .take(4)
            .cloned()
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(l.t("Теги", "Tags")),
            )
            .child(row)
            .when(!suggestions.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(4.)).children(
                    suggestions.into_iter().enumerate().map(|(i, tag)| {
                        let label = format!("{add} {tag}");
                        p.button(("event-tag-suggestion", i), label.clone())
                            .h(px(28.))
                            .px(px(7.))
                            .max_w(px(145.))
                            .text_color(p.muted)
                            .tooltip(crate::appearance::hint(label, p))
                            .child(div().min_w_0().truncate().child(format!("#{tag}")))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                if let Some(edit) = &mut app.calendar.editor {
                                    let draft = &mut edit.current_mut().tags;
                                    let error = draft
                                        .add(Some(&tag), app.lang, cx)
                                        .err()
                                        .map(str::to_owned);
                                    draft.field.focus_handle(cx).focus(win, cx);
                                    edit.error = error;
                                    cx.notify();
                                }
                            }))
                    }),
                ))
            })
    }
}
