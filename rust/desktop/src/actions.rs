#[cfg(all(test, windows))]
pub(crate) mod dictation_rows;
mod models;
pub(crate) use models::ModelMenu;
#[cfg(all(test, windows))]
mod render_test;
use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    recordings::date_time,
    style::icon,
};
use gpui::{prelude::*, *};
use resona_audio::speech::ModelId;
use resona_library::Entry;
use serde_json::{Value, json};

enum Action {
    Delete,
    Retry(ModelId),
    Pick(ModelMenu),
    Edit(Entity<Editor>),
}
pub struct Confirm {
    action: Action,
    id: String,
    title: String,
    revision: i64,
    dictation: bool,
}

fn dictation_text(e: &Entry) -> String {
    e.segments
        .iter()
        .flat_map(|s| s.text.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Keep the original boundaries and metadata. The last phrase takes any
/// extra words, just like the editing dialog in ui/dictations.tsx.
fn corrected(e: &Entry, value: &str) -> Option<Value> {
    let mut words = value.split_whitespace().peekable();
    words.peek()?;
    let mut rows = e.segments.clone();
    if rows.is_empty() {
        return Some(
            json!({"segments":[{"channel":"mic","start":0,"end":e.duration,"text":words.collect::<Vec<_>>().join(" ")}]}),
        );
    }
    let count = rows.len();
    for (i, s) in rows.iter_mut().enumerate() {
        let n = if i + 1 == count {
            usize::MAX
        } else {
            s.text.split_whitespace().count()
        };
        s.text = words.by_ref().take(n).collect::<Vec<_>>().join(" ");
    }
    Some(json!({"segments":rows}))
}

impl Resona {
    fn locked(&self, e: &Entry) -> bool {
        !self.profile.library.is_writable()
            || self.transcription_percent(&e.id).is_some()
            || self.is_analyzing(&e.id)
            || matches!(e.status.as_str(), "recording" | "importing" | "processing")
    }

    fn confirm_entry(
        &mut self,
        id: &str,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let Some(e) = self.profile.library.get(id).filter(|e| !self.locked(e)) else {
            return;
        };
        let dictation = e.kind == "dictation";
        if let Action::Edit(editor) = &action {
            let target = editor.entity_id();
            cx.subscribe_in(editor,win,move |app,_,event,win,cx|{
                if !matches!(app.confirm.as_ref().map(|m|&m.action),Some(Action::Edit(field)) if field.entity_id()==target){return;}
                if *event==EditorEvent::Escape{app.close_confirm(win,cx);}
                cx.notify();
            }).detach();
            editor.focus_handle(cx).focus(win, cx);
        } else {
            self.focus.focus(win, cx);
        }
        self.confirm = Some(Confirm {
            action,
            id: id.to_owned(),
            title: e.title.clone(),
            revision: e.updated_at,
            dictation,
        });
        cx.notify();
    }

    pub fn close_confirm(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.confirm.take().is_none() {
            return false;
        }
        self.focus.focus(win, cx);
        cx.notify();
        true
    }

    fn apply_confirm(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.confirm.as_ref() else {
            return;
        };
        let id = dialog.id.clone();
        let Some(e) = self
            .profile
            .library
            .get(&id)
            .filter(|e| e.updated_at == dialog.revision && !self.locked(e))
        else {
            self.error = Some(
                self.lang
                    .t(
                        "Запись изменилась. Откройте её заново.",
                        "This recording changed. Reopen it.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        };
        let result = match &dialog.action {
            Action::Edit(field) => {
                let Some(patch) = corrected(e, field.read(cx).value()) else {
                    return;
                };
                self.profile.library.update(&id, patch)
            }
            Action::Pick(_) => return,
            Action::Retry(model) => {
                self.transcribe_with_model(id, *model, cx);
                self.close_confirm(win, cx);
                return;
            }
            Action::Delete => {
                let result = if e.extra.get("objectRecord") == Some(&Value::Bool(true)) {
                    if self.archive.busy() {
                        self.error = Some(
                            self.lang
                                .t(
                                    "Дождитесь окончания синхронизации.",
                                    "Wait for sync to finish.",
                                )
                                .into(),
                        );
                        cx.notify();
                        return;
                    }
                    let edit = resona_library::objects::RelationEdit::Remove {
                        id: &id,
                        revision: dialog.revision,
                    };
                    let analyzing = self.analysis_ids().map(str::to_owned).collect();
                    self.profile
                        .library
                        .unlink_relations(&[], &analyzing, Some(edit))
                } else {
                    self.profile.library.remove(&id)
                };
                if self.profile.library.get(&id).is_none() {
                    self.transport = None;
                    self.hits.retain(|hit| hit.id != id);
                    if self.current.as_deref() == Some(&id) {
                        self.current = None;
                        self.editing = None;
                        self.filter = crate::Filter::All;
                    }
                    self.close_confirm(win, cx);
                }
                result
            }
        };
        match result {
            Ok(()) => {
                self.close_confirm(win, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub fn delete_button(&self, e: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let id = e.id.clone();
        let l = self.lang;
        let p = self.palette;
        let locked = self.locked(e);
        let label = if e.kind == "dictation" {
            l.t("Удалить диктовку", "Delete dictation")
        } else {
            l.t("Удалить запись", "Delete recording")
        };
        p.button("delete-recording", label)
            .size(px(34.))
            .flex_none()
            .child(icon(include_bytes!("../art/Trash2.svg"), 16.).text_color(p.muted))
            .when(locked, |el| {
                el.opacity(0.45).cursor_default().tab_stop(false)
            })
            .when(!locked, |el| {
                el.on_click(cx.listener(move |app, _, win, cx| {
                    app.confirm_entry(&id, Action::Delete, win, cx)
                }))
            })
    }

    pub fn confirm_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let dialog = self.confirm.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let (title, action, message) = match (&dialog.action, dialog.dictation) {
            (Action::Delete, true) => (
                l.t("Удалить диктовку?", "Delete dictation?"),
                l.t("Удалить", "Delete"),
                l.t(
                    "Текст и аудио этой диктовки будут удалены.",
                    "This dictation’s text and audio will be deleted.",
                )
                .to_owned(),
            ),
            (Action::Delete, false) => (
                l.t("Удалить запись?", "Delete recording?"),
                l.t("Удалить", "Delete"),
                l.t(
                    "«{}» будет удалена вместе с аудио, заметкой и объектами.",
                    "“{}” and its audio, note, and objects will be deleted.",
                )
                .replace("{}", &dialog.title),
            ),
            (Action::Pick(menu), _) => return self.model_menu(dialog, menu, cx),
            (Action::Retry(_), true) => (
                l.t("Повторить расшифровку?", "Transcribe again?"),
                l.t("Расшифровать", "Transcribe"),
                l.t(
                    "Текущий текст будет заменён новой расшифровкой. Аудио сохранится.",
                    "The current text will be replaced by a new transcription. Audio will be kept.",
                )
                .to_owned(),
            ),
            (Action::Retry(_), false) => (
                l.t("Расшифровать снова?", "Transcribe again?"),
                l.t("Расшифровать", "Transcribe"),
                l.t(
                    "Если обработка завершится успешно, новая расшифровка заменит текущий текст.",
                    "The new transcript will replace the current text once processing finishes.",
                )
                .to_owned(),
            ),
            (Action::Edit(_), _) => (
                l.t("Исправить текст", "Edit text"),
                l.t("Сохранить", "Save"),
                String::new(),
            ),
        };
        let cancel = l.t("Отмена", "Cancel");
        let action = match dialog.action {
            Action::Retry(model) if !dialog.dictation => {
                format!("{action} · {}", crate::models::name(model))
            }
            _ => action.to_owned(),
        };
        let danger = matches!(dialog.action, Action::Delete);
        let disabled = matches!(&dialog.action,Action::Edit(editor) if editor.read(cx).value().trim().is_empty());
        let body = match &dialog.action {
            Action::Edit(field) => div()
                .h(px(174.))
                .bg(p.panel)
                .p(px(10.))
                .rounded(px(10.))
                .child(field.clone())
                .into_any_element(),
            _ => crate::scrollbar::vertical(
                "entry-message-scroll",
                div().max_h(px(150.)).mr(-crate::scrollbar::GUTTER),
                div()
                    .id("entry-message")
                    .pr(crate::scrollbar::GUTTER)
                    .child(message),
                p.ink,
            )
            .into_any_element(),
        };
        let panel = div()
            .id("confirm-recording")
            .role(Role::Dialog)
            .aria_label(title)
            .w(px(450.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .rounded(px(18.))
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        p.secondary_button("cancel-action", cancel)
                            .px(px(14.))
                            .h(px(36.))
                            .child(cancel)
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_confirm(win, cx);
                            })),
                    )
                    .child(
                        p.action_fill(p.control("apply-action", action.clone()), !disabled, danger)
                            .px(px(14.))
                            .h(px(36.))
                            .child(action)
                            .when(!disabled, |el| {
                                el.on_click(
                                    cx.listener(|app, _, win, cx| app.apply_confirm(win, cx)),
                                )
                            }),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(self.palette.scrim())
                .map(crate::motion::shade)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, win, cx| {
                        app.close_confirm(win, cx);
                    }),
                )
                .child(self.palette.enter("actions-dialog", panel, 200)),
        )
    }

    pub fn dictation_card(&self, e: &Entry, index: Option<usize>, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let (day, time) = date_time(e, l);
        let text = dictation_text(e);
        let id = e.id.clone();
        let copy = |key, content: String| {
            let words = StyledText::new(content.clone());
            #[cfg(all(test, windows))]
            if index.is_some() {
                dictation_rows::track_text(words.layout().clone());
            }
            let button = p
                .control(
                    ("copy-dictation", key),
                    l.t("Копировать текст диктовки", "Copy dictation text"),
                )
                .justify_start()
                .hover(|s| s.bg(p.panel))
                .child(div().min_w_0().flex_1().child(words))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(content.clone()))
                });
            if index.is_some() {
                // Compact text and the play glyph share an axis. The narrow
                // layout reduces only the copy hit area's horizontal bleed.
                let inset = if self.profile.size.width <= px(580.) {
                    6.
                } else {
                    12.
                };
                button
                    .mx(px(-inset))
                    .px(px(inset))
                    .py(px(6.))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::NORMAL)
                    .tooltip(crate::appearance::hint(
                        l.t("Нажмите, чтобы скопировать", "Click to copy"),
                        p,
                    ))
            } else {
                button
                    .w_full()
                    .p(px(12.))
                    .text_size(px(16.))
                    .line_height(px(25.))
            }
        };
        let mut card = div()
            .flex()
            .flex_col()
            .pt(px(if index == Some(0) { 6. } else { 8. }))
            .pb(px(8.));
        if index.is_none() {
            card = card
                .gap(px(12.))
                .px(relative(0.05))
                .pb(px(100.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(25.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(l.t("Диктовка", "Dictation")),
                        )
                        .child(div().text_color(p.muted).child(format!("{day} · {time}"))),
                )
                .children(self.transport.clone())
                .children(self.missing_audio(e));
        }
        if !text.is_empty() {
            card = card.child(copy(index.unwrap_or(0), text.clone()));
        }
        let status = if let Some(percent) = self.transcription_percent(&id) {
            format!("{} · {percent}%", l.t("Обработка", "Processing"))
        } else if matches!(e.status.as_str(), "error" | "failed") {
            l.t("Не удалось расшифровать", "Transcription failed")
                .into()
        } else if text.is_empty() {
            l.t("Пока без текста", "No text yet").into()
        } else {
            String::new()
        };
        if let Some(i) = index {
            let player = self.row_player(e, cx).map(|button| button.ml(px(-12.)));
            let has_audio = player.is_some();
            let date = StyledText::new(format!("{day} · {time}"));
            #[cfg(all(test, windows))]
            dictation_rows::track_date(date.layout().clone());
            let actions = div()
                .flex()
                .flex_wrap()
                .items_center()
                .mt(px(2.))
                .gap(px(12.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.muted)
                .children(player)
                .when(!has_audio, |row| {
                    row.child(div().child(crate::player::time(e.duration)))
                })
                .child(
                    p.button(("dictation", i), l.t("Открыть диктовку", "Open dictation"))
                        .h(px(if has_audio { 32. } else { 18. }))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::NORMAL)
                        .child(date)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.current = Some(id.clone());
                            cx.notify();
                        })),
                )
                .when(!status.is_empty(), |row| row.child(status));
            #[cfg(all(test, windows))]
            let actions = actions.on_children_prepainted(dictation_rows::track_actions);
            #[cfg(all(test, windows))]
            let card = card.on_children_prepainted(dictation_rows::track_contents);
            return card.child(actions);
        }
        if !status.is_empty() {
            card = card.child(div().text_color(p.muted).child(status));
        }
        if let Some(original) = e
            .extra
            .get("originalDictation")
            .and_then(Value::as_str)
            .filter(|s| *s != text)
        {
            let label = l.t("Исходная расшифровка", "Original transcription");
            let open = self.original.as_ref() == Some(&e.id);
            let name = id.clone();
            card = card.child(
                p.button("original-dictation", label)
                    .h(px(34.))
                    .justify_start()
                    .child(label)
                    .child(
                        icon(
                            if open {
                                include_bytes!("../art/ChevronUp.svg").as_slice()
                            } else {
                                include_bytes!("../art/ChevronDown.svg").as_slice()
                            },
                            15.,
                        )
                        .text_color(p.muted),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.original = (!open).then(|| name.clone());
                        cx.notify();
                    })),
            );
            if open {
                card = card.child(copy(1, original.to_owned()));
            }
        }
        let edit = l.t("Исправить текст", "Edit text");
        let locked = self.locked(e);
        card.child(
            div()
                .flex()
                .gap(px(6.))
                .items_center()
                .flex_wrap()
                .child(
                    p.secondary_action(p.control("edit-dictation", edit), !locked)
                        .h(px(34.))
                        .px(px(10.))
                        .child(edit)
                        .when(!locked, |el| {
                            el.on_click(cx.listener(move |app, _, win, cx| {
                                let field = cx.new(|cx| {
                                    Editor::new(text.clone(), String::new(), true, cx)
                                        .label(l.t("Текст диктовки", "Dictation text"))
                                });
                                app.confirm_entry(&id, Action::Edit(field), win, cx);
                            }))
                        }),
                )
                .when(!e.tracks.is_empty(), |el| {
                    el.child(self.asr_action(e, self.profile.size.width < px(825.), cx))
                })
                .child(self.delete_button(e, cx)),
        )
    }
}
