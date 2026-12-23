use super::{Picker, Resona, Space, decode, icon};
use crate::editor::{Editor, EditorEvent};
use gpui::{prelude::*, *};
use serde_json::json;

pub(super) struct Draft {
    target: Option<usize>,
    name: Entity<Editor>,
    tags: Entity<Editor>,
    options: Vec<String>,
    picker: Picker,
    dialog: FocusHandle,
    save: FocusHandle,
    cancel: FocusHandle,
    error: Option<String>,
    removing: bool,
}

impl Resona {
    pub(super) fn edit_space(&mut self, edit: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.tasks.has_editor() || !self.profile.library.is_writable() {
            return;
        }
        let l = self.lang;
        let options = self.known_space_tags();
        let target = edit
            .then_some(self.tasks.spaces.selected)
            .and_then(|i| i.checked_sub(1));
        let current = target.and_then(|i| self.tasks.spaces.list.get(i));
        let mut field = |value: String, title: &'static str| {
            let input = cx.new(|cx| Editor::new(value, title.into(), false, cx).label(title));
            cx.subscribe_in(&input, win, |app, field, event, win, cx| {
                let Some(draft) = app.tasks.spaces.draft.as_mut() else {
                    return;
                };
                if *field != draft.name && *field != draft.tags {
                    return;
                }
                match event {
                    EditorEvent::Escape => {
                        app.close_space_editor(win, cx);
                    }
                    EditorEvent::Change => {
                        draft.error = None;
                        cx.notify();
                    }
                    EditorEvent::Submit => app.save_space(win, cx),
                }
            })
            .detach();
            input
        };
        let name = field(
            current.map_or_else(String::new, |s| s.name.clone()),
            l.t("Название пространства", "Space name"),
        );
        let selected = field(
            current.map_or_else(String::new, |s| s.tags.join(", ")),
            l.t("Теги через запятую", "Comma-separated tags"),
        );
        name.focus_handle(cx).focus(win, cx);
        self.tasks.filters.dismiss();
        self.tasks.spaces.draft = Some(Draft {
            target,
            name,
            tags: selected,
            options,
            picker: Picker::new(cx).modal(),
            dialog: cx.focus_handle(),
            save: cx.focus_handle().tab_index(0).tab_stop(true),
            cancel: cx.focus_handle().tab_index(0).tab_stop(true),
            error: None,
            removing: false,
        });
        cx.notify();
    }

    pub(in crate::tasks) fn close_space_editor(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &mut self.tasks.spaces;
        let Some(draft) = &mut state.draft else {
            return false;
        };
        if draft.picker.handle_navigation(false, win, cx) {
            return true;
        }
        if draft.removing {
            draft.removing = false;
            draft.name.focus_handle(cx).focus(win, cx);
        } else {
            state.draft = None;
            if let Some(menu) = state.menu.get() {
                menu.trigger().focus(win, cx);
            } else {
                self.focus.focus(win, cx);
            }
        }
        cx.notify();
        true
    }

    fn save_space(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let l = self.lang;
        let state = &mut self.tasks.spaces;
        let Some(draft) = &mut state.draft else {
            return;
        };
        let mut next = state.list.clone();
        let mut save = || -> Result<usize, String> {
            if !self.profile.library.is_writable()
                || decode(self.profile.library.settings()) != next
            {
                return Err(l
                    .t(
                        "Пространства изменились. Откройте настройки заново.",
                        "Spaces changed. Reopen this dialog.",
                    )
                    .into());
            }
            if draft.removing {
                if let Some(index) = draft.target {
                    next.remove(index);
                }
                return Ok(0);
            }
            let name = draft.name.read(cx).value();
            let space = Space::new(name, draft.tags.read(cx).value()).ok_or_else(|| {
                l.t(
                    "Укажите название и до 24 тегов. Не больше 48 символов в каждом поле.",
                    "Enter a name and up to 24 tags. Use up to 48 characters per name or tag.",
                )
                .to_owned()
            })?;
            let key = space.name.to_lowercase();
            if key == "все"
                || key == "all"
                || next
                    .iter()
                    .enumerate()
                    .any(|(i, s)| Some(i) != draft.target && s.name.to_lowercase() == key)
            {
                return Err(l
                    .t("Это название уже занято.", "This name is already in use.")
                    .into());
            }
            if let Some(i) = draft.target {
                next[i] = space;
                Ok(i + 1)
            } else {
                next.push(space);
                Ok(next.len())
            }
        };
        let result = save().and_then(|selected| {
            self.profile
                .library
                .update_settings(json!({"taskSpaces":next}))
                .map(|()| selected)
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(selected) => {
                state.list = next;
                state.selected = 0;
                self.tasks.filters = Default::default();
                self.tasks.scroll = ScrollHandle::new();
                draft.removing = false;
                draft.picker.dismiss();
                self.close_space_editor(win, cx);
                self.select_space(selected, cx);
            }
            Err(error) => {
                draft.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(in crate::tasks) fn space_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let draft = self.tasks.spaces.draft.as_ref()?;
        let l = self.lang;
        let p = self.palette;
        let title = if draft.removing {
            l.t("Удалить пространство?", "Delete space?")
        } else if draft.target.is_some() {
            l.t("Изменить пространство", "Edit space")
        } else {
            l.t("Новое пространство", "New space")
        };
        let cancel = l.t("Отмена", "Cancel");
        let delete = l.t("Удалить пространство", "Delete space");
        let save = if draft.removing {
            l.t("Удалить", "Delete")
        } else {
            l.t("Сохранить", "Save")
        };
        let name = |field: &Entity<Editor>| {
            self.setting_field(
                div()
                    .min_w_0()
                    .flex_1()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(9.))
                    .child(field.clone()),
            )
        };
        let mut panel = div()
            .id("edit-task-space")
            .role(Role::Dialog)
            .aria_label(title)
            .tab_group()
            .tab_stop(false)
            .track_focus(&draft.dialog)
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .rounded(px(18.))
            .w(px(440.))
            .max_w_full()
            .max_h_full()
            .bg(p.card)
            .shadow(p.floating_shadow())
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .capture_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                let Some(draft) = &app.tasks.spaces.draft else {
                    return;
                };
                if draft.picker.is_open() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => {
                        app.close_space_editor(win, cx);
                    }
                    "tab" => {
                        let first = if draft.removing {
                            draft.cancel.clone()
                        } else {
                            draft.name.focus_handle(cx)
                        };
                        if event.keystroke.modifiers.shift {
                            if first.is_focused(win) {
                                draft.save.focus(win, cx);
                            } else {
                                win.focus_prev(cx);
                            }
                        } else if draft.save.is_focused(win) {
                            first.focus(win, cx);
                        } else {
                            win.focus_next(cx);
                        }
                    }
                    _ => return,
                }
                win.prevent_default();
                cx.stop_propagation();
            }));
        if draft.removing {
            panel = panel.child(l.t(
                "Задачи, события и теги сохранятся.",
                "Tasks, events and tags will be kept.",
            ));
        } else {
            let mut tags_row = div().flex().gap(px(6.)).child(name(&draft.tags));
            if !draft.options.is_empty() {
                tags_row = tags_row.child(self.known_tag_picker(
                    "space-tags",
                    &draft.tags,
                    &draft.options,
                    &draft.picker,
                    |app| app.tasks.spaces.draft.as_mut().map(|d| &mut d.picker),
                    |app| app.tasks.spaces.draft.as_ref().map(|d| &d.tags),
                    cx,
                ));
            }
            panel = panel.child(div().flex().child(name(&draft.name)))
                .child(tags_row)
                .child(div().text_size(px(12.)).line_height(px(18.)).text_color(p.muted).child(l.t(
                    "Подойдёт любой из тегов. Новым задачам и событиям добавим первый тег. Если список пуст, тегом станет название.",
                    "Any matching tag includes an item. New tasks and events get the first tag. Leave tags empty to use the space name."
                )));
        }
        panel = panel
            .when_some(draft.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("space-error")
                        .role(Role::Alert)
                        .text_size(px(13.))
                        .child(e),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .justify_end()
                    .when(draft.target.is_some() && !draft.removing, |row| {
                        row.child(
                            p.button("remove-space", delete)
                                .size(px(34.))
                                .mr_auto()
                                .tooltip(crate::appearance::hint(delete, p))
                                .child(
                                    icon(include_bytes!("../../../art/Trash2.svg"), 16.)
                                        .text_color(p.muted),
                                )
                                .on_click(cx.listener(|app, _, win, cx| {
                                    if let Some(draft) = &mut app.tasks.spaces.draft {
                                        draft.removing = true;
                                        draft.error = None;
                                        draft.cancel.focus(win, cx);
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(
                        p.button("cancel-space", cancel)
                            .track_focus(&draft.cancel)
                            .px(px(10.))
                            .h(px(34.))
                            .child(cancel)
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_space_editor(win, cx);
                            })),
                    )
                    .child(
                        p.action_fill(
                            p.control("save-space", save).track_focus(&draft.save),
                            true,
                            draft.removing,
                        )
                        .h(px(34.))
                        .px(px(12.))
                        .child(save)
                        .on_click(cx.listener(|app, _, win, cx| app.save_space(win, cx))),
                    ),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .absolute()
                .inset_0()
                .p(px(18.))
                .occlude()
                .bg(p.scrim())
                .map(crate::motion::shade)
                .flex()
                .items_center()
                .justify_center()
                .child(p.enter("space-dialog-enter", panel, 180)),
        )
    }
}
