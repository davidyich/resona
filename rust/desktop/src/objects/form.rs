mod export;
mod material;
pub(super) use material::thumbnail;
pub(super) mod recording;
mod relations;
pub(crate) use relations::{RelationHost, Relations};
mod save;
use save::NEW_KIND;
#[cfg(all(test, windows))]
pub(super) mod render_test;
mod sources;

use super::picker::{Menu, OptionIcon, OptionRow, Picker};
use super::*;
use resona_library::objects::{CatalogType, aliases, can_reclassify, object_mention_ids};
use std::cell::{Ref, RefCell};
use uuid::Uuid;

const FIELD_HEIGHT: f32 = 36.;

pub(super) struct Form {
    scroll: ScrollHandle,
    proposal: Option<String>,
    graph_draft: Option<GraphDraft>,
    error: Option<String>,
    material: Option<material::Material>,
    export: export::Export,
    thumbnail: Option<std::sync::Arc<RenderImage>>,
    original: Option<Target>,
    recording: Option<Recording>,
    kind: String,
    title: Entity<Editor>,
    description: Entity<Editor>,
    aliases: Entity<Editor>,
    url: Entity<Editor>,
    custom_name: Entity<Editor>,
    type_description: Entity<Editor>,
    relations: relations::Relations,
    kind_picker: Picker,
    sources_expanded: bool,
    navigation_blocked: bool,
    rendered_input: RefCell<Option<FormInput>>,
    draft_index: cache::Draft,
}

#[derive(PartialEq, Eq)]
struct FormInput {
    valid: bool,
    blocked: bool,
    material: bool,
    type_description: bool,
    mentions: Vec<String>,
}

impl Form {
    pub(super) fn observes(&self, field: &Entity<Editor>) -> bool {
        [
            &self.title,
            &self.description,
            &self.aliases,
            &self.url,
            &self.custom_name,
            &self.type_description,
        ]
        .contains(&field)
    }

    fn input_state(&self, app: &Resona, catalog: &[CatalogType], cx: &App) -> FormInput {
        let show_relations = app.profile.library.settings()["showObjects"] == true;
        let type_description = self.kind == NEW_KIND && {
            let key = self.custom_key(cx);
            !catalog.iter().any(|t| t.key == key)
        };
        FormInput {
            valid: !self.locked(app) && self.valid(catalog, cx),
            blocked: self.blocked(cx),
            material: self.original.as_ref().is_some_and(|target| {
                target.topic["file"].is_object()
                    || (self.kind == "link"
                        && target.topic["url"].as_str() == Some(self.url.read(cx).value()))
            }),
            type_description,
            mentions: if show_relations {
                self.relations.mentions(cx).to_vec()
            } else {
                Vec::new()
            },
        }
    }

    pub(super) fn input_changed(&self, app: &Resona, cx: &App) -> bool {
        if self.material.is_some() {
            return false;
        }
        let catalog = app.objects.cache.catalog(&app.profile.library);
        // The editor redraws its own text and popups. Only changes visible
        // outside the editor need to notify the root.
        self.rendered_input.borrow().as_ref() != Some(&self.input_state(app, &catalog, cx))
    }

    fn relation_index<'a>(
        &'a self,
        app: &'a Resona,
        persisted: Option<(&str, &Value)>,
        mentions: &[String],
        cx: &App,
    ) -> Ref<'a, cache::Index> {
        let lib = &app.profile.library;
        if lib.settings()["showObjects"] == true
            && let Some((entry, topic)) = persisted
            && (self
                .relations
                .related
                .iter()
                .map(String::as_str)
                .ne(list(&topic["related"]).iter().filter_map(Value::as_str))
                || (self.description.read(cx).value() != string(&topic["description"])
                    && mentions != object_mention_ids(string(&topic["description"])).as_slice()))
        {
            return self
                .draft_index
                .index(lib, mentions, &self.relations.related, || {
                    (entry, self.relations.draft_topic(topic, cx))
                });
        }
        app.objects.cache.index(lib)
    }
}
struct GraphDraft {
    placement: graph::Placement,
    source: String,
    task_status: String,
    status_picker: Picker,
}
struct Recording {
    id: String,
    revision: i64,
    index: Option<usize>,
}

fn matches(topic: &Value, query: &str) -> bool {
    let q = resona_library::normalize_topic_text(query);
    q.is_empty()
        || [&topic["title"], &topic["customType"], &topic["description"]]
            .into_iter()
            .chain(list(&topic["aliases"]))
            .any(|field| resona_library::normalize_topic_text(string(field)).contains(&q))
}
fn remove_field(topic: &mut Value, key: &str) {
    topic.as_object_mut().unwrap().remove(key);
}

impl Resona {
    pub(crate) fn review_proposal(
        &mut self,
        topic: Value,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = string(&topic["id"]).to_owned();
        if !self.chat.has_proposal(&id) || !self.can_leave_form(cx) {
            return;
        }
        if topic["type"] == "task" {
            self.review_assistant_task(&id, topic, win, cx);
            return;
        }
        let key = topic_type_key(&topic);
        let new_type = topic["type"] == "custom"
            && !type_catalog(&self.profile.library)
                .iter()
                .any(|t| t.key == key);
        self.object_form(None, cx);
        if let Some(Dialog::Editor(edit)) = &mut self.objects.dialog {
            edit.proposal = Some(id);
            edit.kind = if new_type { NEW_KIND.into() } else { key };
            edit.title.update(cx, |field, cx| {
                field.set_value(string(&topic["title"]).into(), cx)
            });
            edit.description.update(cx, |field, cx| {
                field.set_value(string(&topic["description"]).into(), cx)
            });
            if new_type {
                edit.custom_name.update(cx, |field, cx| {
                    field.set_value(string(&topic["customType"]).into(), cx)
                });
            }
            edit.title.focus_handle(cx).focus(win, cx);
        }
        cx.notify();
    }

    pub(super) fn new_standalone_object(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.objects.filter == "task" && self.profile.library.settings()["showTasks"] != false {
            self.task_from_object(None, Value::Null, win, cx);
            return;
        }
        self.object_form(None, cx);
        if let Some(Dialog::Editor(edit)) = &self.objects.dialog {
            edit.title.focus_handle(cx).focus(win, cx);
        }
    }

    pub(super) fn new_graph_object(
        &mut self,
        placement: graph::Placement,
        source: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.object_form(None, cx);
        if let Some(Dialog::Editor(edit)) = &mut self.objects.dialog {
            edit.relations.related.push(source.clone());
            edit.graph_draft = Some(GraphDraft {
                placement,
                source,
                task_status: "todo".into(),
                status_picker: Picker::new(cx),
            });
            edit.title.focus_handle(cx).focus(win, cx);
        }
    }

    fn new_recording_object(
        &mut self,
        id: &str,
        index: Option<usize>,
        kind: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let Some(e) = self.profile.library.get(id) else {
            return;
        };
        if self.is_analyzing(id)
            || !self.profile.library.is_writable()
            || matches!(e.status.as_str(), "recording" | "processing" | "importing")
            || index.is_some_and(|i| i >= e.segments.len())
        {
            return;
        }
        if kind == "task" {
            self.create_segment_task(id, index, win, cx);
            return;
        }
        let recording = Recording {
            id: id.into(),
            revision: e.updated_at,
            index,
        };
        self.object_form(None, cx);
        if let Some(Dialog::Editor(edit)) = &mut self.objects.dialog {
            edit.kind = kind.into();
            edit.recording = Some(recording);
            edit.title.focus_handle(cx).focus(win, cx);
        }
    }

    pub fn segment_actions(
        &self,
        entry: &Entry,
        index: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (p, l) = (self.palette, self.lang);
        let prefs = self.profile.library.settings();
        let objects = prefs["showObjects"] == true;
        let mut actions = div().ml_auto().flex_none();
        if (!objects && prefs["showTasks"] == false)
            || entry.kind == "dictation"
            || index >= entry.segments.len()
        {
            return actions;
        }
        let label = if objects {
            l.t("Связать объект с репликой", "Link object to segment")
        } else {
            l.t("Создать задачу из реплики", "Create task from segment")
        };
        let disabled = self.is_analyzing(&entry.id)
            || !self.profile.library.is_writable()
            || matches!(
                entry.status.as_str(),
                "recording" | "processing" | "importing"
            );
        let id = entry.id.clone();
        actions = actions.child(
            p.button(("segment-add", index), label)
                .size(px(28.))
                .when(self.profile.size.width > px(780.), |d| {
                    d.opacity(0.)
                        .group_hover("transcript-row", |s| s.opacity(1.))
                        .focus(|s| s.opacity(1.))
                })
                .tooltip(crate::appearance::hint(label, p))
                .child(icon(include_bytes!("../../art/Plus.svg"), 16.).text_color(p.muted))
                .when(disabled, |d| {
                    d.opacity(0.45).cursor_default().tab_stop(false)
                })
                .when(!disabled, |d| {
                    d.on_click(cx.listener(move |app, _, win, cx| {
                        app.new_recording_object(
                            &id,
                            Some(index),
                            if objects { "term" } else { "task" },
                            win,
                            cx,
                        )
                    }))
                }),
        );
        actions
    }

    pub(super) fn object_form(&mut self, original: Option<Target>, cx: &mut Context<Self>) {
        let topic = original.as_ref().map(|t| &t.topic).unwrap_or(&Value::Null);
        let l = self.lang;
        let kind = if original.is_some() {
            topic_type_key(topic)
        } else {
            self.objects.history.clear();
            self.objects.cursor = 0;
            match self.objects.filter.as_str() {
                "" | "file" | "fact" => "term".into(),
                key => key.into(),
            }
        };
        let aliases = list(&topic["aliases"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let label = l.t("Описание", "Description");
        let scroll = ScrollHandle::new();
        let refs = crate::editor::References::new(
            &self.profile.library,
            l,
            original.as_ref().map(|t| t.entry.as_str()),
            original.as_ref().map(Target::id),
        )
        .with_palette(self.palette);
        let description = cx.new(|cx| {
            Editor::new(string(&topic["description"]).into(), "".into(), true, cx)
                .label(label)
                .markdown(l)
                .compact_markdown()
                .references(refs)
                .document_flow(panel_editor_scroll(&scroll))
        });
        let relations = Relations::new(
            RelationHost::Object,
            original.as_ref().map(|t| t.entry.as_str()),
            topic,
            &description,
            l,
            cx,
        );
        let type_description = cx.new(|cx| {
            let label = l.t("Описание типа", "Type description");
            Editor::new(String::new(), label.into(), true, cx)
                .label(label)
                .document_flow(panel_editor_scroll(&scroll))
        });
        let form = Form {
            scroll,
            proposal: None,
            graph_draft: None,
            error: None,
            material: None,
            export: export::Export::Idle,
            thumbnail: None,
            kind,
            title: observe_input(
                cx.new(|cx| {
                    Editor::new(
                        string(&topic["title"]).into(),
                        l.t("Название объекта", "Object title").into(),
                        false,
                        cx,
                    )
                    .label(l.t("Название", "Title"))
                }),
                cx,
            ),
            description: observe_input(description, cx),
            aliases: input(
                aliases,
                l.t(
                    "Другие названия через запятую",
                    "Other names, separated by commas",
                ),
                cx,
            ),
            url: input(
                string(&topic["url"]).into(),
                l.t("Адрес ссылки", "Web address"),
                cx,
            ),
            custom_name: input(String::new(), l.t("Название типа", "Type name"), cx),
            type_description: observe_input(type_description, cx),
            relations,
            kind_picker: Picker::new(cx),
            sources_expanded: false,
            navigation_blocked: false,
            rendered_input: RefCell::default(),
            draft_index: cache::Draft::default(),
            recording: None,
            original,
        };
        form.load_thumbnail(&self.profile.library, cx);
        self.objects.dialog = Some(Dialog::Editor(Box::new(form)));
        cx.notify();
    }
    pub(super) fn save_object_form(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Editor(edit)) = &self.objects.dialog else {
            return;
        };
        if edit.material.is_some() {
            return;
        }
        if edit.locked(self) {
            self.object_error(resona_library::Error::Changed);
            cx.notify();
            return;
        }
        let standalone = edit.original.is_none() && edit.recording.is_none();
        let analyzing = self.analysis_ids().map(str::to_owned).collect();
        match edit.persist(&mut self.profile.library, self.lang, &analyzing, cx) {
            Ok(()) => {
                if let Some(draft) = &edit.graph_draft {
                    self.objects.graph.placement = Some(draft.placement.clone());
                }
                if let Some(id) = &edit.proposal {
                    self.chat.created_proposal(id);
                }
                if standalone {
                    self.objects.filter.clear();
                }
                self.objects.dismiss()
            }
            Err(resona_assistant::Error::Library(error)) => self.object_error(error),
            Err(error) => {
                if let Some(Dialog::Editor(form)) = &mut self.objects.dialog {
                    form.error = Some(error.to_string());
                }
            }
        }
        cx.notify()
    }
    fn history_object(&mut self, forward: bool, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave_form(cx) {
            return;
        }
        let current = self.objects.cursor;
        let next = if forward {
            current + 1
        } else {
            current.saturating_sub(1)
        };
        if let Some(target) = self.objects.history.get(next).cloned() {
            self.objects.cursor = next;
            self.object_form(Some(target), cx);
            if let Some(Dialog::Editor(edit)) = &self.objects.dialog {
                edit.title.focus_handle(cx).focus(win, cx);
            }
        }
    }

    pub(crate) fn navigate_object(
        &mut self,
        forward: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return;
        };
        if edit.material.is_some()
            || edit.kind_picker.handle_navigation(forward, win, cx)
            || edit
                .relations
                .kind_picker
                .handle_navigation(forward, win, cx)
            || edit
                .graph_draft
                .as_mut()
                .is_some_and(|draft| draft.status_picker.handle_navigation(forward, win, cx))
        {
            return;
        }
        if !forward && self.objects.cursor == 0 {
            if self.can_leave_form(cx) {
                self.close_objects_overlay(win, cx);
            }
        } else {
            self.history_object(forward, win, cx);
        }
    }

    pub(super) fn render_object_form(&self, edit: &Form, cx: &Context<Self>) -> Stateful<Div> {
        if let Some(state) = &edit.material {
            return self.render_material(state, cx);
        }
        let p = self.palette;
        let l = self.lang;
        let title = match (edit.kind.as_str(), edit.original.is_some()) {
            ("task", true) => l.t("Изменить задачу", "Edit task"),
            ("task", false) => l.t("Новая задача", "New task"),
            (_, true) => l.t("Редактировать объект", "Edit object"),
            (_, false) => l.t("Добавить объект", "Add object"),
        };
        let lib = &self.profile.library;
        let mut heading = div().flex().flex_col().flex_none().gap(px(8.));
        if self.objects.history.len() > 1 {
            heading =
                heading.child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .when(self.objects.cursor > 0, |d| {
                            d.child(
                                p.button("history-back", l.t("Назад", "Back"))
                                    .size(px(32.))
                                    .child(
                                        icon(include_bytes!("../../art/ArrowLeft.svg"), 16.)
                                            .text_color(p.muted),
                                    )
                                    .on_click(cx.listener(|app, _, win, cx| {
                                        app.history_object(false, win, cx)
                                    })),
                            )
                        })
                        .when(self.objects.cursor + 1 < self.objects.history.len(), |d| {
                            d.child(
                                p.button("history-next", l.t("Вперёд", "Forward"))
                                    .size(px(32.))
                                    .child(icon(icons::FORWARD, 16.).text_color(p.muted))
                                    .on_click(cx.listener(|app, _, win, cx| {
                                        app.history_object(true, win, cx)
                                    })),
                            )
                        }),
                );
        }
        let raw_catalog = self.objects.cache.catalog(lib);
        let state = edit.input_state(self, &raw_catalog, cx);
        let mut catalog = raw_catalog.to_vec();
        for item in &mut catalog {
            if !item.key.starts_with("custom:") {
                item.label = type_label(&item.key, l == Language::Ru, false).to_owned()
            }
        }
        if lib.settings()["showObjects"] == true {
            catalog.push(resona_library::objects::CatalogType {
                key: NEW_KIND.to_owned(),
                label: l.t("Новый тип…", "New type…").to_owned(),
                count: 0,
                pending: 0,
            });
        }
        let label = catalog
            .iter()
            .find(|t| t.key == edit.kind)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| edit.kind.clone());
        let allow_change = edit
            .original
            .as_ref()
            .is_none_or(|o| o.topic["type"] != "file" && o.topic["type"] != "task");
        let locked = edit.locked(self);
        let valid = state.valid;
        let height = px(FIELD_HEIGHT);
        let type_title = l.t("Тип объекта", "Object type");
        let kind = p
            .control("kind", type_title)
            .aria_value(label.clone())
            .px(px(10.))
            .h(height)
            .max_w(px(160.))
            .bg(p.active)
            .child(self.type_symbol(&edit.kind, 16.))
            .child(div().min_w_0().truncate().child(label));
        let kind = if allow_change && !locked {
            let rows = catalog
                .iter()
                .filter(|t| {
                    ((can_reclassify(&t.key) || t.key == NEW_KIND)
                        && lib.settings()["showObjects"] == true
                        && (t.key != "fact"
                            || edit
                                .original
                                .as_ref()
                                .is_some_and(|o| o.topic["type"] == "fact")))
                        || (t.key == "link" && edit.proposal.is_none())
                        || (edit.original.is_none()
                            && t.key == "task"
                            && lib.settings()["showTasks"] != false)
                })
                .map(|t| OptionRow {
                    key: t.key.clone(),
                    label: t.label.clone(),
                    glyph: Some(OptionIcon::new(self.type_glyph(&t.key), 16.)),
                    selected: t.key == edit.kind,
                })
                .collect();
            edit.kind_picker.render(
                kind.role(Role::ComboBox)
                    .hover(|d| d.bg(p.field_hover()))
                    .child(
                        icon(include_bytes!("../../art/ChevronDown.svg"), 14.)
                            .flex_none()
                            .text_color(p.muted),
                    ),
                Menu {
                    id: "object-kind-options",
                    label: type_title,
                    height,
                    multiple: false,
                    rows,
                },
                self,
                cx,
                |app| match &mut app.objects.dialog {
                    Some(Dialog::Editor(edit)) => Some(&mut edit.kind_picker),
                    _ => None,
                },
                Resona::choose_object_kind,
            )
        } else {
            div().child(kind.role(Role::Label).cursor_default().tab_stop(false))
        };
        heading = heading.child(
            self.appearance.observe(
                "object-heading",
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(height)
                            .px(px(10.))
                            .rounded(px(9.))
                            .bg(p.active)
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(edit.title.clone()),
                    )
                    .child(kind)
                    .child(self.object_close(cx)),
            ),
        );
        let mut form = div().flex().flex_col().gap(px(14.));
        if edit.kind == "task"
            && let Some(draft) = &edit.graph_draft
        {
            form = form.child(self.graph_task_status(draft, cx));
        }
        if edit.kind == "link" {
            form = form.child(self.object_input("", &edit.url, FIELD_HEIGHT))
        }
        if let Some(target) = &edit.original
            && state.material
        {
            form = form.child(
                self.appearance
                    .observe("material-file", self.material_action(edit, target, cx)),
            );
            if let export::Export::Failed(message) = edit.export {
                form = form.child(
                    div()
                        .id("material-export-error")
                        .role(Role::Alert)
                        .text_color(self.object_color("red"))
                        .child(message),
                );
            }
        }
        if edit.kind == NEW_KIND {
            form = form
                .child(self.object_input(
                    l.t("Название типа", "Type name"),
                    &edit.custom_name,
                    FIELD_HEIGHT,
                ))
                .child(div().text_size(px(12.)).text_color(p.muted).child(l.t(
                    "Одинаковые названия объединяются без учёта регистра.",
                    "Names are matched regardless of case.",
                )));
            if state.type_description {
                form = form.child(self.object_textarea(
                    l.t("Описание типа", "Type description"),
                    &edit.type_description,
                ));
            }
        }
        form = form.child(self.appearance.observe(
            "object-description",
            div().child(self.object_field(
                l.t("Описание", "Description"),
                &edit.description,
                div(),
            )),
        ));
        if edit.kind != "task" {
            form = form.child(self.object_input("", &edit.aliases, FIELD_HEIGHT))
        }
        let show_relations = lib.settings()["showObjects"] == true;
        let mut current = None;
        if show_relations || edit.original.is_some() {
            let persisted = edit.original.as_ref().and_then(|target| {
                let entry = lib.get(&target.entry)?;
                let topic = entry
                    .objects
                    .iter()
                    .find(|topic| topic["id"] == target.id())?;
                Some((entry.id.as_str(), topic))
            });
            let index = edit.relation_index(self, persisted, &state.mentions, cx);
            current = persisted
                .map(|(_, topic)| topic)
                .or_else(|| edit.original.as_ref().map(|target| &target.topic))
                .and_then(|topic| index.group(lib, &topic_key(topic)));
            if show_relations {
                form = form.child(self.cached_object_relations(
                    &edit.relations,
                    &index,
                    current.as_ref(),
                    &state.mentions,
                    &catalog,
                    cx,
                ));
            }
        }
        let (count, sources) = self.object_sources(edit, current.as_ref(), cx);
        if let Some(sources) = sources {
            form = form.child(sources)
        }
        if locked {
            form = form.child(
                div()
                    .id("object-locked")
                    .role(Role::Status)
                    .text_color(p.muted)
                    .child(l.t(
                        "Запись изменилась или обрабатывается.",
                        "This recording has changed or is still being processed.",
                    )),
            );
        }
        let navigation_warning = state.blocked.then(|| {
            div()
                .id("object-navigation-warning")
                .role(Role::Status)
                .text_size(px(13.))
                .text_color(p.muted)
                .child(l.t(
                    "Сначала сохраните изменения или отмените их.",
                    "Save or cancel your changes first.",
                ))
        });
        if let Some(message) = &edit.error {
            form = form.child(
                div()
                    .id("object-form-error")
                    .role(Role::Alert)
                    .text_color(self.object_color("red"))
                    .child(message.clone()),
            );
        }
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .flex_none()
            .gap(px(8.));
        if let Some(old) = edit.original.clone() {
            if old.topic["type"] == "task" {
                let t = old.clone();
                buttons = buttons.child(
                    p.button("open-task", l.t("Изменить задачу", "Edit task"))
                        .h(px(36.))
                        .px(px(10.))
                        .child(l.t("Изменить задачу", "Edit task"))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if !app.can_leave_form(cx) {
                                return;
                            }
                            app.objects.dismiss();
                            app.edit_task_by_id(&t.entry, t.id(), win, cx)
                        })),
                );
            }
            buttons = buttons.child(
                p.danger_secondary(
                    p.control("delete", l.t("Удалить объект", "Delete object")),
                    true,
                )
                .tooltip(crate::appearance::hint(
                    l.t("Удалить объект", "Delete object"),
                    p,
                ))
                .size(px(36.))
                .child(icon(include_bytes!("../../art/Trash2.svg"), 16.))
                .on_click(cx.listener(move |app, _, _, cx| {
                    if !app.can_leave_form(cx) {
                        return;
                    }
                    app.objects.dialog = Some(Dialog::Delete(old.clone()));
                    cx.notify()
                })),
            );
        }
        if count > 0 {
            buttons = buttons.child(self.source_button(count, edit.sources_expanded, cx));
        }
        let save_label = if edit.original.is_some() {
            l.t("Сохранить", "Save")
        } else {
            l.t("Добавить", "Add")
        };
        let actions = self.appearance.observe(
            "object-form-actions",
            buttons
                .child(div().flex_1())
                .child(
                    p.button("cancel-object", l.t("Отмена", "Cancel"))
                        .h(px(36.))
                        .px(px(14.))
                        .bg(p.active)
                        .child(l.t("Отмена", "Cancel"))
                        .on_click(cx.listener(|app, _, win, cx| {
                            app.close_objects_overlay(win, cx);
                        })),
                )
                .child(
                    p.primary(p.control("save-object", save_label), valid)
                        .h(px(36.))
                        .px(px(14.))
                        .child(save_label)
                        .when(valid, |d| {
                            d.on_click(cx.listener(|app, _, _, cx| app.save_object_form(cx)))
                        }),
                ),
        );
        edit.rendered_input.replace(Some(state));
        self.object_panel(title)
            .tab_group()
            .child(heading)
            .child(self.object_scroll_area("object-form", &edit.scroll, form))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .children(navigation_warning)
                    .child(actions),
            )
    }

    fn graph_task_status(&self, draft: &GraphDraft, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let rows: Vec<_> = [
            ("todo", l.t("К выполнению", "To do")),
            ("active", l.t("В работе", "In progress")),
        ]
        .into_iter()
        .chain(
            list(&self.profile.library.settings()["taskStatuses"])
                .iter()
                .map(|status| (string(&status["id"]), string(&status["name"]))),
        )
        .chain([("done", l.t("Готово", "Done"))])
        .map(|(key, name)| OptionRow {
            key: key.to_owned(),
            label: name.to_owned(),
            glyph: None,
            selected: key == draft.task_status,
        })
        .collect();
        let label = l.t("Статус задачи", "Task status");
        let current = rows
            .iter()
            .find(|row| row.selected)
            .map(|row| row.label.clone())
            .unwrap_or_else(|| l.t("К выполнению", "To do").into());
        let height = px(36.);
        draft.status_picker.render(
            p.control("graph-task-status", label)
                .role(Role::ComboBox)
                .aria_value(current.clone())
                .h(height)
                .w_full()
                .px(px(10.))
                .justify_between()
                .bg(p.active)
                .hover(|style| style.bg(p.field_hover()))
                .child(div().truncate().child(current))
                .child(icon(include_bytes!("../../art/ChevronDown.svg"), 14.).text_color(p.muted)),
            Menu {
                id: "graph-task-status-options",
                label,
                height,
                multiple: false,
                rows,
            },
            self,
            cx,
            |app| match &mut app.objects.dialog {
                Some(Dialog::Editor(edit)) => {
                    edit.graph_draft.as_mut().map(|d| &mut d.status_picker)
                }
                _ => None,
            },
            |app, key, _, _| {
                if let Some(Dialog::Editor(edit)) = &mut app.objects.dialog
                    && let Some(draft) = &mut edit.graph_draft
                {
                    draft.task_status = key.into();
                }
            },
        )
    }

    pub(super) fn link_picker(
        &self,
        id: &str,
        revision: i64,
        query: &Entity<Editor>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let label = l.t("Связать с объектом", "Link to object");
        let mut form = self
            .object_dialog(label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label)
                    .child(self.object_close(cx)),
            )
            .child(self.object_input("", query, 36.));
        let query = query.read(cx).value();
        for (i, g) in groups(&self.profile.library)
            .iter()
            .filter(|g| {
                !matches!(string(&g.primary.topic["type"]), "link" | "file")
                    && matches(g.primary.topic, query)
            })
            .enumerate()
        {
            let name = string(&g.primary.topic["title"]).to_owned();
            let own = g.occurrences.iter().find(|o| o.entry.id == id);
            if own.is_some_and(|o| !o.reference) {
                continue;
            }
            let linked = own.is_some();
            let topic = own.map_or(g.primary.id(), |o| o.id()).to_owned();
            let entry = id.to_owned();
            form = form.child(
                p.button(("object-link", i), name.clone())
                    .h(px(34.))
                    .flex_none()
                    .px(px(8.))
                    .justify_start()
                    .child(self.object_symbol(g.primary.topic, 15.))
                    .child(div().flex_1().truncate().child(name))
                    .when(linked, |d| {
                        d.child(
                            icon(include_bytes!("../../art/Check.svg"), 15.).text_color(p.accent),
                        )
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        match app
                            .profile
                            .library
                            .link_object(&entry, revision, &topic, !linked)
                        {
                            Err(e) => app.object_error(e),
                            Ok(()) => {
                                app.close_objects_overlay(win, cx);
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        form
    }
    pub fn return_to_object(&self, entry: &Entry, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if self.objects.source.as_ref() != Some(&entry.id) {
            return None;
        }
        let target = self.objects.history.get(self.objects.cursor)?;
        let p = self.palette;
        let label = self.lang.t("Вернуться к объекту", "Back to object");
        Some(
            p.button(
                "return-object",
                format!("{} · {}", label, string(&target.topic["title"])),
            )
            .size(px(34.))
            .flex_none()
            .tooltip(crate::appearance::hint(label, p))
            .child(icon(include_bytes!("../../art/ArrowLeft.svg"), 16.).text_color(p.muted))
            .on_click(cx.listener(|app, _, win, cx| app.restore_object(win, cx))),
        )
    }

    fn restore_object(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let Some(target) = self.objects.history.get(self.objects.cursor) else {
            return;
        };
        let lib = &self.profile.library;
        let Some(refreshed) = lib.get(&target.entry).and_then(|e| {
            e.objects
                .iter()
                .find(|t| t["id"] == target.id() && topic_enabled(lib.settings(), t))
                .map(|t| Target::new(e, t))
        }) else {
            self.objects.dismiss();
            self.object_error(resona_library::Error::Changed);
            cx.notify();
            return;
        };
        self.objects.history[self.objects.cursor] = refreshed.clone();
        self.current = None;
        self.objects.source = None;
        self.refresh_transport(cx);
        self.object_form(Some(refreshed), cx);
        if let Some(Dialog::Editor(edit)) = &self.objects.dialog {
            edit.title.focus_handle(cx).focus(win, cx);
        }
    }
}
