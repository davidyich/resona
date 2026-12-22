use super::*;
use resona_library::{
    normalize_topic_text,
    objects::{COLORS, CatalogType, can_reclassify},
};

mod grid;
#[cfg(all(test, windows))]
pub(super) mod render_test;
use grid::Grid;
const SIZE: f32 = 34.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Edit,
    Merge,
    Remove,
}

pub(super) struct StyleEdit {
    scroll: ScrollHandle,
    revision: u64,
    source: Option<CatalogType>,
    catalog: Vec<CatalogType>,
    name: Entity<Editor>,
    description: Entity<Editor>,
    query: Entity<Editor>,
    symbol: String,
    color: String,
    action: Action,
    target: Option<String>,
    pub(super) destination: picker::Picker,
    delete_objects: bool,
    icons: Grid,
    colors: Grid,
}

impl StyleEdit {
    fn custom(&self) -> bool {
        self.source
            .as_ref()
            .is_none_or(|t| t.key.starts_with("custom:"))
    }
    fn describe(&self) -> bool {
        self.custom()
            || self
                .source
                .as_ref()
                .is_some_and(|t| matches!(t.key.as_str(), "person" | "project" | "term" | "task"))
    }
    fn issue(&self, l: Language, cx: &App) -> Option<&'static str> {
        if self.action != Action::Edit || !self.custom() {
            return None;
        }
        let value = self.name.read(cx).value();
        if self.source.as_ref().is_some_and(|t| t.label == value) {
            return None;
        }
        let name = normalize_topic_text(value);
        if name.is_empty() || value.encode_utf16().count() > 60 {
            return Some(l.t("Введите название типа.", "Enter a type name."));
        }
        let collision = self.catalog.iter().any(|t| {
            self.source.as_ref().is_none_or(|from| from.key != t.key)
                && (normalize_topic_text(&t.label) == name
                    || (!t.key.starts_with("custom:")
                        && normalize_topic_text(type_label(&t.key, l == Language::Ru, false))
                            == name))
        });
        collision.then(|| {
            l.t(
                "Тип с таким названием уже есть.",
                "A type with this name already exists.",
            )
        })
    }
    fn valid(&self, l: Language, cx: &App) -> bool {
        if self.action == Action::Edit {
            return self.issue(l, cx).is_none()
                && (!self.custom() || !self.description.read(cx).value().trim().is_empty());
        }
        let Some(source) = &self.source else {
            return false;
        };
        if self.action == Action::Remove {
            if !self.custom() {
                return false;
            }
            if self.delete_objects || source.count + source.pending == 0 {
                return self.target.is_none();
            }
        }
        self.target.as_ref().is_some_and(|key| {
            source.key != *key && can_reclassify(key) && self.catalog.iter().any(|t| t.key == *key)
        })
    }
}

fn field(
    value: String,
    label: &'static str,
    placeholder: &'static str,
    limit: usize,
    scroll: Option<&ScrollHandle>,
    cx: &mut Context<Resona>,
) -> Entity<Editor> {
    let field = cx.new(|cx| {
        let editor = Editor::new(value, placeholder.into(), scroll.is_some(), cx).label(label);
        match scroll {
            Some(scroll) => editor.document_flow(panel_editor_scroll(scroll)),
            None => editor,
        }
    });
    cx.subscribe(&field, |app, editor, event, cx| {
        let Some(Dialog::Style(edit)) = &mut app.objects.dialog else {
            return;
        };
        if editor != edit.query && editor != edit.name && editor != edit.description {
            return;
        }
        match event {
            EditorEvent::Escape => app.objects.close_dialog(),
            EditorEvent::Submit if editor == edit.query => {}
            EditorEvent::Submit => app.save_style(cx),
            EditorEvent::Change => {}
        }
        cx.notify();
    })
    .detach();
    if limit != 0 {
        cx.subscribe(&field, move |_, editor, event, cx| {
            if !matches!(event, EditorEvent::Change) {
                return;
            }
            let value = editor.read(cx).value();
            if value.len() <= limit {
                return;
            }
            let mut size = 0;
            if let Some((at, _)) = value.char_indices().find(|(_, c)| {
                size += c.len_utf16();
                size > limit
            }) {
                let truncated = value[..at].to_string();
                editor.update(cx, |field, cx| field.set_value(truncated, cx));
            }
        })
        .detach();
    }
    field
}

impl Resona {
    fn edit_style(
        &mut self,
        source: Option<CatalogType>,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.lang;
        let lib = &self.profile.library;
        let key = source.as_ref().map(|t| t.key.as_str()).unwrap_or("");
        let saved = list(&lib.settings()["topicStyles"])
            .iter()
            .find(|style| style["key"] == key)
            .unwrap_or(&Value::Null);
        let scroll = ScrollHandle::new();
        let style = StyleEdit {
            revision: lib.revision(),
            catalog: type_catalog(lib),
            name: field(
                source.as_ref().map(|t| t.label.clone()).unwrap_or_default(),
                l.t("Название типа", "Type name"),
                l.t(
                    "Название типа, например Компания",
                    "Type name, e.g. Company",
                ),
                60,
                None,
                cx,
            ),
            description: field(
                string(&saved["description"]).into(),
                l.t("Описание типа", "Type description"),
                l.t(
                    "Компании и бренды, например Яндекс и Apple.",
                    "Companies and brands such as Apple and Google.",
                ),
                500,
                Some(&scroll),
                cx,
            ),
            query: field(
                String::new(),
                l.t("Поиск иконок", "Search icons"),
                l.t("Поиск иконок", "Search icons"),
                0,
                None,
                cx,
            ),
            scroll,
            symbol: saved["icon"]
                .as_str()
                .unwrap_or_else(|| default_icon(key))
                .into(),
            color: saved["color"].as_str().unwrap_or("accent").into(),
            source,
            action,
            target: None,
            destination: picker::Picker::new(cx).modal(),
            delete_objects: false,
            icons: Grid::new(icons::SYMBOLS.len(), cx),
            colors: Grid::new(COLORS.len(), cx),
        };
        if action == Action::Edit {
            let focus = if style.custom() {
                &style.name
            } else {
                &style.query
            };
            focus.read(cx).focus_handle(cx).focus(win, cx);
        } else if style
            .source
            .as_ref()
            .is_some_and(|t| t.count + t.pending > 0)
        {
            style.destination.trigger().focus(win, cx);
        } else {
            self.focus.focus(win, cx);
        }
        self.objects.dialog = Some(Dialog::Style(Box::new(style)));
        cx.notify();
    }

    fn save_style(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Style(edit)) = &self.objects.dialog else {
            return;
        };
        let l = self.lang;
        if !edit.valid(l, cx) {
            return;
        }
        if edit.action == Action::Remove && self.archive.busy() {
            self.notify_user(
                l.t(
                    "Дождитесь окончания синхронизации.",
                    "Wait for sync to finish.",
                ),
                cx,
            );
            return;
        }
        let source = edit.source.as_ref().map(|t| t.key.as_str());
        let name = edit.name.read(cx).value().trim();
        let mut patch = match edit.action {
            Action::Remove if edit.target.is_none() => {
                json!({"kind":"remove","deleteObjects":edit.delete_objects})
            }
            Action::Merge | Action::Remove => json!({"kind":"merge","target":edit.target}),
            Action::Edit => {
                let mut patch = json!({"kind":"save","icon":edit.symbol,"color":edit.color});
                if edit.custom() {
                    patch["name"] = name.into()
                }
                if edit.describe() {
                    patch["description"] = edit.description.read(cx).value().trim().into()
                }
                patch
            }
        };
        if let Some(key) = source {
            patch["source"] = key.into()
        }
        let mut analyzing = self
            .analysis_ids()
            .map(str::to_owned)
            .collect::<HashSet<_>>();
        if let Some((id, _)) = &self.asr {
            analyzing.insert(id.clone());
        }
        match self
            .profile
            .library
            .change_topic_type(&patch, edit.revision, &analyzing)
        {
            Ok(()) => {
                if let Some(source) = source {
                    match edit.action {
                        Action::Remove | Action::Merge => {
                            self.objects.filter.remap(source, edit.target.as_deref())
                        }
                        Action::Edit if source.starts_with("custom:") => {
                            let key =
                                format!("custom:{}", resona_library::normalize_topic_text(name));
                            self.objects.filter.remap(source, Some(&key));
                        }
                        Action::Edit => {}
                    }
                }
                self.objects.dialog = Some(Dialog::Types)
            }
            Err(resona_library::Error::InvalidEntry) => {
                self.error = Some(
                    l.t(
                        "Проверьте название, описание и выбранные типы объектов.",
                        "Check the name, description and selected object types.",
                    )
                    .into(),
                )
            }
            Err(e) => self.object_error(e),
        }
        cx.notify();
    }

    fn type_panel(&self, title: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        self.object_panel(title).w(px(454.)).gap(px(12.)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_none()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(17.))
                        .child(title),
                )
                .child(self.object_close(cx).size(px(SIZE))),
        )
    }
    pub(super) fn render_types(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let mut rows = div().flex().flex_col().gap(px(6.));
        for (i, t) in type_catalog(&self.profile.library).into_iter().enumerate() {
            let item = t.clone();
            let edit = format!("{} · {}", l.t("Изменить тип", "Edit type"), t.label);
            let mut row = div().flex().flex_none().items_center().gap(px(4.)).child(
                p.button(("style", i), edit)
                    .flex_1()
                    .min_w_0()
                    .h(px(SIZE))
                    .px(px(8.))
                    .justify_start()
                    .gap(px(11.))
                    .child(self.type_symbol(&t.key, 18.))
                    .child(div().min_w_0().flex_1().truncate().child(t.label.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(t.count.to_string()),
                    )
                    .child(icon(include_bytes!("../../art/Pencil.svg"), 14.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.edit_style(Some(item.clone()), Action::Edit, win, cx)
                    })),
            );
            let custom = t.key.starts_with("custom:");
            let merge = can_reclassify(&t.key) && t.count + t.pending > 0;
            let mut reserved = 0.;
            for (show, action, id, label, img) in [
                (
                    merge,
                    Action::Merge,
                    "merge-type",
                    l.t("Объединить с другим типом", "Merge into another type"),
                    icons::MERGE,
                ),
                (
                    custom,
                    Action::Remove,
                    "delete-type",
                    l.t("Удалить тип", "Delete type"),
                    include_bytes!("../../art/Trash2.svg").as_slice(),
                ),
            ] {
                if !show {
                    reserved += SIZE + 4.;
                    continue;
                }
                let item = t.clone();
                let label = format!("{label} · {}", t.label);
                row = row.child(
                    p.icon_button((id, i), label)
                        .size(px(SIZE))
                        .flex_none()
                        .child(icon(img, 16.).text_color(p.muted))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.edit_style(Some(item.clone()), action, win, cx)
                        })),
                );
            }
            row = row.pr(px(reserved));
            rows = rows.child(row);
        }
        let add = l.t("Новый тип", "New type");
        let done = l.t("Готово", "Done");
        self.type_panel(l.t("Типы объектов", "Object types"), cx)
            .child(self.object_scroll_area("topic-type-list", &self.objects.types_scroll, rows))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.))
                    .flex_none()
                    .child(
                        p.secondary_button("add-type", add)
                            .h(px(SIZE))
                            .px(px(12.))
                            .child(
                                icon(include_bytes!("../../art/Plus.svg"), 16.).text_color(p.ink),
                            )
                            .child(add)
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.edit_style(None, Action::Edit, win, cx)
                            })),
                    )
                    .child(
                        p.primary(p.control("types-done", done), true)
                            .h(px(SIZE))
                            .px(px(12.))
                            .child(done)
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_objects_overlay(win, cx);
                            })),
                    ),
            )
    }

    pub(super) fn render_style(&self, edit: &StyleEdit, cx: &Context<Self>) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let new = edit.source.is_none();
        let (title, label) = match edit.action {
            Action::Merge => (
                l.t("Объединить типы", "Merge types"),
                l.t("Объединить", "Merge"),
            ),
            Action::Remove => (
                l.t("Удалить тип?", "Delete type?"),
                if edit.delete_objects {
                    l.t("Удалить тип и объекты", "Delete type and objects")
                } else if edit.target.is_some() {
                    l.t("Перенести и удалить тип", "Move and delete type")
                } else {
                    l.t("Удалить тип", "Delete type")
                },
            ),
            Action::Edit if new => (
                l.t("Новый тип", "New type"),
                l.t("Создать тип", "Create type"),
            ),
            Action::Edit => (l.t("Изменить тип", "Edit type"), l.t("Сохранить", "Save")),
        };
        let mut body = div().flex().flex_col().gap(px(12.));
        let name = div()
            .flex_none()
            .flex()
            .gap(px(10.))
            .items_center()
            .min_h(px(SIZE))
            .child(icon(symbol(&edit.symbol), 21.).text_color(self.object_color(&edit.color)));
        body = body.child(if edit.custom() && edit.action == Action::Edit {
            name.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.object_input("", &edit.name, SIZE)),
            )
        } else {
            name.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(edit.name.read(cx).value().to_owned()),
            )
        });
        if edit.action == Action::Edit {
            if let Some(issue) = edit
                .issue(l, cx)
                .filter(|_| !edit.name.read(cx).value().is_empty())
            {
                body = body.child(
                    div()
                        .flex_none()
                        .text_color(self.object_color("red"))
                        .text_size(px(12.))
                        .child(issue),
                );
            }
            if edit.describe() {
                body=body.child(div().flex_none().flex().flex_col().gap(px(6.))
                  .child(self.object_textarea(l.t("Описание типа","Type description"),&edit.description))
                  .child(div().text_size(px(12.)).line_height(px(16.)).text_color(p.muted)
                  .child(l.t("Опишите, какие слова и объекты распознавать при анализе.","Describe which words and objects to recognize during analysis."))));
            }
            body = body.child(self.style_grid(edit, cx));
        } else if let Some(source) = &edit.source {
            let (count, pending) = (source.count, source.pending);
            let hint = if count + pending == 0 {
                l.t(
                    "Этот тип пока не используется.",
                    "This type is currently unused.",
                )
                .to_owned()
            } else {
                let removing = edit.action == Action::Remove;
                let label = if removing {
                    l.t(
                        "Что сделать с объектами и предложениями?",
                        "What should happen to objects and suggestions?",
                    )
                } else {
                    l.t("Перенести в тип", "Move to type")
                };
                let mut options = edit
                    .catalog
                    .iter()
                    .filter(|t| can_reclassify(&t.key) && t.key != source.key)
                    .map(|t| picker::OptionRow {
                        key: t.key.clone(),
                        label: if removing {
                            if l == Language::Ru {
                                format!("Перенести в «{}»", t.label)
                            } else {
                                format!("Move to {}", t.label)
                            }
                        } else {
                            t.label.clone()
                        },
                        glyph: Some(picker::OptionIcon::new(self.type_glyph(&t.key), 16.)),
                        selected: edit.target.as_ref() == Some(&t.key),
                    })
                    .collect::<Vec<_>>();
                if removing {
                    options.push(picker::OptionRow {
                        key: String::new(),
                        label: l.t("Удалить вместе с типом", "Delete with the type").into(),
                        glyph: Some(picker::OptionIcon::new(
                            (
                                include_bytes!("../../art/Trash2.svg"),
                                self.object_color("red"),
                            ),
                            16.,
                        )),
                        selected: edit.delete_objects,
                    });
                }
                let caption = options
                    .iter()
                    .find(|row| row.selected)
                    .map(|row| row.label.clone())
                    .unwrap_or_else(|| l.t("Выбрать…", "Choose…").to_owned());
                let trigger = p
                    .button("type-target", label)
                    .role(Role::ComboBox)
                    .aria_value(caption.clone())
                    .w_full()
                    .h(px(SIZE))
                    .px(px(10.))
                    .bg(p.secondary)
                    .child(div().min_w_0().flex_1().truncate().child(caption))
                    .child(crate::picker::chevron(edit.destination.is_open(), p.muted));
                body = body.child(div().flex_none().child(label)).child(
                    edit.destination
                        .render(
                            trigger,
                            picker::Menu {
                                id: "type-target-options",
                                label,
                                height: px(SIZE),
                                multiple: false,
                                rows: options,
                            },
                            self,
                            cx,
                            |app| match &mut app.objects.dialog {
                                Some(Dialog::Style(e)) => Some(&mut e.destination),
                                _ => None,
                            },
                            |app, key, _, _| {
                                if let Some(Dialog::Style(e)) = &mut app.objects.dialog {
                                    e.delete_objects = key.is_empty();
                                    e.target = (!key.is_empty()).then(|| key.to_owned());
                                }
                            },
                        )
                        .flex_none(),
                );
                let effect = if removing && edit.target.is_none() && !edit.delete_objects {
                    l.t("Выберите другой тип или удалите объекты и предложения. Записи и заметки сохранятся.",
                        "Choose a new type or delete the objects and suggestions. Recordings and notes will stay.")
                } else if edit.delete_objects {
                    l.t("Записи и заметки сохранятся. Связи с удалёнными объектами исчезнут, текст упоминаний останется.",
                        "Recordings and notes will stay. Links to deleted objects will be removed, keeping the mention text.")
                } else if edit.custom() {
                    l.t("При переносе сохранятся источники и связи. Исходный тип исчезнет из списка.",
                        "Moving keeps sources and links and removes the original type.")
                } else {
                    l.t(
                        "Источники и связи сохранятся. Встроенный тип останется доступен.",
                        "Sources and links will be kept. The built-in type will remain available.",
                    )
                };
                if l == Language::Ru {
                    format!("Объектов — {count}, предложений — {pending}. {effect}")
                } else {
                    format!("Objects — {count}. Pending suggestions — {pending}. {effect}")
                }
            };
            body = body.child(
                div()
                    .flex_none()
                    .text_color(p.muted)
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .child(hint),
            );
        }
        let cancel = l.t("Отмена", "Cancel");
        let enabled = edit.valid(l, cx);
        let actions = div()
            .flex()
            .flex_none()
            .justify_end()
            .flex_wrap()
            .gap(px(8.))
            .when(edit.action == Action::Edit && edit.custom(), |actions| {
                actions.when_some(edit.source.clone(), |actions, source| {
                    let delete = l.t("Удалить тип", "Delete type");
                    actions.child(
                        p.button("remove-style", delete)
                            .tooltip(crate::appearance::hint(delete, p))
                            .mr_auto()
                            .size(px(SIZE))
                            .child(
                                icon(include_bytes!("../../art/Trash2.svg"), 16.)
                                    .text_color(self.object_color("red")),
                            )
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.edit_style(Some(source.clone()), Action::Remove, win, cx)
                            })),
                    )
                })
            })
            .child(
                p.secondary_button("cancel-style", cancel)
                    .h(px(SIZE))
                    .px(px(12.))
                    .child(cancel)
                    .on_click(cx.listener(|app, _, _, cx| app.manage_object_types(cx))),
            )
            .child(
                p.action_fill(
                    p.control("save-style", label),
                    enabled,
                    edit.action == Action::Remove,
                )
                .h(px(SIZE))
                .px(px(12.))
                .child(label)
                .when(enabled, |d| {
                    d.on_click(cx.listener(|app, _, _, cx| app.save_style(cx)))
                }),
            );
        self.type_panel(title, cx)
            .child(self.object_scroll_area("type-fields", &edit.scroll, body))
            .child(actions)
    }
}

#[cfg(all(
    test,
    target_os = "macos",
    feature = "gpu-probe",
    feature = "test-channel"
))]
mod tests {
    use super::{Action, Dialog, Resona, type_catalog};
    use crate::{Phase, Profile, setup::render_test::keys};
    use gpui::{AnyWindowHandle, TestAppContext, px, size};
    use serde_json::json;

    #[gpui::test]
    fn removal_needs_confirmation_after_choosing_the_last_option(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let mut profile =
            Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())]).unwrap();
        profile
            .library
            .update_settings(
                json!({"showObjects":true,"listen":false,"autoSync":false,"modelsReviewed":true}),
            )
            .unwrap();
        let id = profile
            .library
            .create_object(
                json!({"id":"team-a","type":"custom","customType":"Team","title":"A","at":0}),
            )
            .unwrap();
        let source = type_catalog(&profile.library)
            .into_iter()
            .find(|t| t.key == "custom:team")
            .unwrap();
        cx.update(crate::editor::init);
        let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app
        });
        let entity = cx.read(|cx| handle.entity(cx)).unwrap();
        let window: AnyWindowHandle = handle.into();
        cx.update(|cx| {
            window.update(cx, |_, win, cx| {
                for cancel in [true, false] {
                    entity.update(cx, |app, cx| {
                        app.edit_style(Some(source.clone()), Action::Remove, win, cx);
                        app.save_style(cx);
                        assert!(app.profile.library.get(&id).is_some());
                    });
                    win.draw(cx).clear(cx);
                    keys(win, cx, &["down", "end", "escape"]).unwrap();
                    let Some(Dialog::Style(edit)) = &entity.read(cx).objects.dialog else {
                        panic!("Escape closed the parent")
                    };
                    assert!(!edit.delete_objects && edit.destination.trigger().is_focused(win));
                    keys(win, cx, &["down", "end", "enter"]).unwrap();
                    let app = entity.read(cx);
                    let Some(Dialog::Style(edit)) = &app.objects.dialog else {
                        panic!("Enter committed the dialog")
                    };
                    assert!(edit.delete_objects && !edit.destination.is_open());
                    assert!(app.profile.library.get(&id).is_some());
                    if cancel {
                        keys(win, cx, &["escape"]).unwrap();
                    } else {
                        keys(win, cx, &["tab", "tab", "enter"]).unwrap();
                    }
                    let app = entity.read(cx);
                    assert!(matches!(app.objects.dialog, Some(Dialog::Types)));
                    assert_eq!(app.profile.library.get(&id).is_some(), cancel);
                }
                win.remove_window();
            })
        })
        .unwrap();
    }
}
