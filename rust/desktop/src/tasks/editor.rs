use super::{
    TaskId,
    model::{apply_status, lookup, save_checked, status, statuses, string, strings, tags},
    stage_icon,
};
use crate::{
    Resona,
    editor::{Editor, EditorEvent, References},
    objects::{
        form::{RelationHost, Relations},
        panel_editor_scroll,
    },
    picker::{Cursor, Select},
    settings::ACTION_HEIGHT,
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use resona_library::objects::aliases;
use serde_json::{Value, json};

mod assignee;
mod details;
#[cfg(all(
    test,
    any(windows, target_os = "macos"),
    feature = "gpu-probe",
    feature = "test-channel"
))]
mod quick_test;
#[cfg(all(test, windows))]
mod render_test;
mod schedule;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Status,
    Duration,
    Priority,
}

const DURATIONS: [i64; 8] = [15, 30, 45, 60, 90, 120, 180, 240];

pub(super) struct Form {
    dialog: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    assistant_id: Option<String>,
    id: Option<TaskId>,
    recording: Option<Recording>,
    original: Value,
    title: Entity<Editor>,
    description: Entity<Editor>,
    tags: Entity<Editor>,
    tag_names: Vec<String>,
    tag_picker: crate::objects::picker::Picker,
    aliases: Entity<Editor>,
    schedule: Entity<Editor>,
    assignee: assignee::Assignee,
    stage: String,
    priority: String,
    minutes: i64,
    relations: Relations,
    navigation_blocked: bool,
    picker: Option<Choice>,
    cursor: Cursor,
    when: schedule::Schedule,
    scroll: ScrollHandle,
    details: bool,
    disclosure: details::Disclosure,
    details_button: FocusHandle,
    delete_button: FocusHandle,
    inherited_tags: Vec<String>,
    added: usize,
    remove: bool,
    error: Option<String>,
}

struct Recording {
    id: String,
    revision: i64,
    segment: Option<usize>,
}

fn input(
    cx: &mut Context<Resona>,
    win: &Window,
    text: String,
    label: &'static str,
    multiline: bool,
) -> Entity<Editor> {
    let field = cx.new(|cx| Editor::new(text, label.into(), multiline, cx));
    observe(field, win, cx)
}

fn observe(field: Entity<Editor>, win: &Window, cx: &mut Context<Resona>) -> Entity<Editor> {
    cx.subscribe_in(&field, win, |app, field, event, win, cx| {
        let Some(form) = app.tasks.editor.as_mut() else {
            return;
        };
        match event {
            EditorEvent::Escape => {
                app.close_tasks_overlay(win, cx);
            }
            EditorEvent::Submit if field == &form.tags => {
                let values = tags(field.read(cx).value());
                if !values.is_empty() {
                    field.update(cx, |field, cx| {
                        field.set_value(format!("{}, ", values.join(", ")), cx)
                    });
                }
            }
            EditorEvent::Submit => app.commit_task(win, cx),
            EditorEvent::Change => {
                if field == &form.description {
                    form.assignee.description_changed(
                        field.read(cx).value(),
                        &app.profile.library,
                        &mut form.relations,
                    );
                } else if form.assignee.text.as_ref() == Some(field) {
                    form.assignee.name = field.read(cx).value().to_owned();
                }
                form.error = None;
                cx.notify();
            }
        }
    })
    .detach();
    field
}

fn local_time(time: i64) -> Option<String> {
    Timestamp::from_millisecond(time).ok().map(|t| {
        t.to_zoned(TimeZone::system())
            .strftime("%Y-%m-%d %H:%M")
            .to_string()
    })
}

fn optional(value: &mut Value, key: &str, text: &str) {
    if text.trim().is_empty() {
        value.as_object_mut().unwrap().remove(key);
    } else {
        value[key] = json!(text.trim());
    }
}

fn optional_list(value: &mut Value, key: &str, list: &[String]) {
    if list.is_empty() {
        value.as_object_mut().unwrap().remove(key);
    } else {
        value[key] = json!(list);
    }
}

impl Form {
    fn standalone(&self) -> bool {
        !self.remove && self.id.is_none() && self.recording.is_none() && self.assistant_id.is_none()
    }

    fn can_save(&self, cx: &App) -> bool {
        let entered_tags = tags(self.tags.read(cx).value());
        self.remove
            || !self.title.read(cx).value().trim().is_empty()
            || !self.description.read(cx).value().trim().is_empty()
            || (!entered_tags.is_empty() && entered_tags != self.inherited_tags)
    }

    fn dirty(&self, app: &Resona, cx: &App) -> bool {
        let original = &self.original;
        let stages = statuses(app.profile.library.settings(), app.lang);
        !self.relations.unlinked.is_empty()
            || self
                .relations
                .related
                .iter()
                .map(String::as_str)
                .ne(strings(original, "related"))
            || self.title.read(cx).value() != string(original, "title")
            || self.description.read(cx).value() != string(original, "description")
            || self.assignee.dirty(&self.relations)
            || self.tags.read(cx).value()
                != strings(original, "tags").collect::<Vec<_>>().join(", ")
            || self.aliases.read(cx).value()
                != strings(original, "aliases").collect::<Vec<_>>().join(", ")
            || self.schedule.read(cx).value()
                != original["scheduledAt"]
                    .as_i64()
                    .and_then(local_time)
                    .unwrap_or_default()
            || self.stage != stages[status(original, &stages)].id
            || self.minutes != original["durationMinutes"].as_i64().unwrap_or(30)
            || self.priority != original["priority"].as_str().unwrap_or("normal")
    }

    fn check_related_destination(
        &self,
        lib: &resona_library::Library,
        l: Language,
    ) -> Result<(), String> {
        if self.relations.created.is_empty() {
            return Ok(());
        }
        if !lib.is_writable() || lib.settings()["showTasks"] == false {
            return Err(l
                .t("Задачу нельзя сохранить.", "This task cannot be saved.")
                .into());
        }
        if let Some(id) = &self.id {
            lookup(lib, id, l)?;
        }
        if let Some(recording) = &self.recording
            && lib.get(&recording.id).is_none_or(|e| {
                e.updated_at != recording.revision
                    || super::model::locked(e)
                    || e.kind == "dictation"
                    || e.extra.get("objectRecord") == Some(&Value::Bool(true))
                    || recording.segment.is_some_and(|i| i >= e.segments.len())
            })
        {
            return Err(resona_library::Error::Changed.to_string());
        }
        Ok(())
    }

    fn topic(&self, l: Language, cx: &App) -> Result<Value, &'static str> {
        let mut topic = self.original.clone();
        let title = self.title.read(cx).value().trim();
        let description = self.description.read(cx).value();
        let tags = assignee::task_tags(self.tags.read(cx).value(), description);
        if title.is_empty() && description.trim().is_empty() && tags.is_empty() {
            return Err(l.t(
                "Введите название, описание или тег.",
                "Enter a title, description or tag.",
            ));
        }
        let title = if title.is_empty() {
            l.t("Новая задача", "New task")
        } else {
            title
        };
        if title.encode_utf16().count() > 240
            || description.encode_utf16().count() > 3000
            || !self.assignee.valid(&self.relations)
            || self.relations.related.len() > 64
        {
            return Err(l.t("Проверьте поля задачи.", "Check the task fields."));
        }
        if tags.len() > 24 || tags.iter().any(|tag| tag.encode_utf16().count() > 48) {
            return Err(l.t(
                "Не больше 24 тегов, каждый до 48 знаков.",
                "Use up to 24 tags, each up to 48 characters.",
            ));
        }
        let aliases = aliases(self.aliases.read(cx).value().split(','), title);
        topic["title"] = json!(title);
        topic["origin"] = "manual".into();
        if description.trim().is_empty() {
            topic.as_object_mut().unwrap().remove("description");
        } else {
            topic["description"] = json!(description);
        }
        self.assignee.write(&mut topic, &self.relations);
        optional_list(&mut topic, "aliases", &aliases);
        optional_list(&mut topic, "tags", &tags);
        optional_list(&mut topic, "related", &self.relations.related);
        apply_status(&mut topic, &self.stage);
        topic["priority"] = json!(self.priority);
        topic["durationMinutes"] = json!(self.minutes);
        let scheduled = self.schedule.read(cx).value().trim();
        if scheduled.is_empty() {
            topic.as_object_mut().unwrap().remove("scheduledAt");
        } else if topic["scheduledAt"]
            .as_i64()
            .and_then(local_time)
            .as_deref()
            != Some(scheduled)
        {
            let tz = TimeZone::system();
            let invalid = l.t(
                "Проверьте дату и время задачи.",
                "Check the task date and time.",
            );
            let dt = scheduled.parse::<DateTime>().map_err(|_| invalid)?;
            let time = tz.to_timestamp(dt).map_err(|_| invalid)?;
            if tz.to_datetime(time) != dt {
                return Err(invalid);
            }
            topic["scheduledAt"] = json!(time.as_millisecond());
        }
        if !resona_library::topic_valid(&topic) {
            return Err(l.t("Проверьте поля задачи.", "Check the task fields."));
        }
        Ok(topic)
    }
}

impl Resona {
    pub(crate) fn task_relations_mut(&mut self) -> Option<&mut Relations> {
        self.tasks.editor.as_mut().map(|form| &mut form.relations)
    }

    pub fn create_segment_task(
        &mut self,
        entry: &str,
        index: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.profile.library.get(entry) else {
            return;
        };
        self.task_from_object(
            Some((entry, source.updated_at, index)),
            Value::Null,
            win,
            cx,
        );
    }

    pub(crate) fn task_from_object(
        &mut self,
        recording: Option<(&str, i64, Option<usize>)>,
        draft: Value,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lib = &self.profile.library;
        if lib.settings()["showTasks"] == false
            || !lib.is_writable()
            || recording.is_some_and(|(id, revision, index)| {
                self.is_analyzing(id)
                    || lib.get(id).is_none_or(|source| {
                        source.updated_at != revision
                            || source.kind == "dictation"
                            || super::model::locked(source)
                            || source.extra.get("objectRecord") == Some(&Value::Bool(true))
                            || index.is_some_and(|i| i >= source.segments.len())
                    })
            })
        {
            self.error = Some(
                self.lang
                    .t(
                        "Не удалось добавить задачу к записи.",
                        "Could not add a task to this recording.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let recording = recording.map(|(entry, revision, segment)| Recording {
            id: entry.to_owned(),
            revision,
            segment,
        });
        let mut topic =
            json!({"id":uuid::Uuid::new_v4().to_string(),"at":0,"type":"task","origin":"manual"});
        for key in ["title", "description", "aliases", "related", "tags"] {
            if let Some(value) = draft.get(key).filter(|v| !v.is_null()) {
                topic[key] = value.clone();
            }
        }
        self.show_task(None, false, topic, recording, win, cx);
        if let Some(form) = self.tasks.editor.as_mut()
            && let Some(items) = draft["created"].as_array()
        {
            form.relations.created = items.clone();
        }
    }

    pub fn close_tasks_overlay(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self
            .tasks
            .editor
            .as_mut()
            .is_some_and(|f| f.tag_picker.handle_navigation(false, win, cx))
            || self.close_space_editor(win, cx)
            || self.close_task_assignee(win, cx)
            || self.close_task_schedule(win, cx)
        {
            return true;
        }
        if let Some(form) = self.tasks.editor.as_mut()
            && form.picker.take().is_some()
        {
            cx.notify();
            return true;
        }
        if self.tasks.editor.take().is_some() {
            self.focus.focus(win, cx);
            cx.notify();
            return true;
        }
        self.tasks.filters.close(win, cx)
            || (self.page == crate::Page::Tasks && cx.stop_active_drag(win))
    }

    pub(super) fn open_task(
        &mut self,
        id: Option<&TaskId>,
        remove: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.lang;
        let lib = &self.profile.library;
        if !lib.is_writable() || id.is_some_and(|id| self.is_analyzing(&id.entry)) {
            return;
        }
        let original = if let Some(id) = id {
            match lookup(lib, id, l) {
                Ok((entry, index)) => entry.objects[index].clone(),
                Err(message) => {
                    self.error = Some(message);
                    cx.notify();
                    return;
                }
            }
        } else {
            json!({"id":uuid::Uuid::new_v4().to_string(),"at":0,"type":"task","origin":"manual"})
        };
        let mut original = original;
        let inherited = if id.is_none() {
            self.new_task_tags()
        } else {
            Vec::new()
        };
        if !inherited.is_empty() {
            original["tags"] = json!(inherited);
        }
        self.show_task(id, remove, original, None, win, cx);
        if let Some(form) = &mut self.tasks.editor {
            form.inherited_tags = inherited;
        }
    }

    pub(crate) fn review_assistant_task(
        &mut self,
        id: &str,
        mut topic: Value,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.chat.has_proposal(id) || self.profile.library.settings()["showTasks"] == false {
            return;
        }
        let created = topic.as_object_mut().and_then(|v| v.remove("created"));
        self.show_task(None, false, topic, None, win, cx);
        if let Some(form) = self.tasks.editor.as_mut() {
            form.assistant_id = Some(id.to_owned());
            if let Some(Value::Array(created)) = created {
                form.relations.created = created;
            }
        }
    }

    fn show_task(
        &mut self,
        id: Option<&TaskId>,
        remove: bool,
        original: Value,
        recording: Option<Recording>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.lang;
        let list = statuses(self.profile.library.settings(), l);
        let stage = list[status(&original, &list)].id.clone();
        let entry = id.map(|t| t.entry.as_str());
        let refs = References::new(
            &self.profile.library,
            l,
            entry.or_else(|| recording.as_ref().map(|r| r.id.as_str())),
            id.map(|t| t.topic.as_str()),
        )
        .with_palette(self.palette);
        let label = l.t("Описание", "Description");
        let scroll = ScrollHandle::new();
        let description = cx.new(|cx| {
            Editor::new(
                string(&original, "description").into(),
                label.into(),
                true,
                cx,
            )
            .label(label)
            .markdown(l)
            .compact_markdown()
            .document_min_height(px(ACTION_HEIGHT))
            .document_flow(panel_editor_scroll(&scroll))
            .references(refs)
        });
        let relations = Relations::new(RelationHost::Task, entry, &original, &description, l, cx);
        let form = Form {
            dialog: cx.focus_handle(),
            cancel: cx.focus_handle().tab_stop(true),
            save: cx.focus_handle().tab_stop(true),
            assistant_id: None,
            id: id.cloned(),
            recording,
            relations,
            navigation_blocked: false,
            picker: None,
            cursor: Cursor::default(),
            when: schedule::Schedule::default(),
            scroll,
            details: false,
            disclosure: Default::default(),
            details_button: cx.focus_handle().tab_index(0).tab_stop(true),
            delete_button: cx.focus_handle().tab_index(0).tab_stop(true),
            inherited_tags: Vec::new(),
            added: 0,
            title: input(
                cx,
                win,
                string(&original, "title").to_owned(),
                l.t("Название задачи", "Task name"),
                false,
            ),
            description: observe(description, win, cx),
            tag_names: self.known_space_tags(),
            tag_picker: crate::objects::picker::Picker::new(cx).modal(),
            tags: input(
                cx,
                win,
                strings(&original, "tags").collect::<Vec<_>>().join(", "),
                l.t("Добавить теги", "Add tags"),
                false,
            ),
            aliases: input(
                cx,
                win,
                strings(&original, "aliases").collect::<Vec<_>>().join(", "),
                l.t("Другие названия", "Aliases"),
                false,
            ),
            schedule: input(
                cx,
                win,
                original["scheduledAt"]
                    .as_i64()
                    .and_then(local_time)
                    .unwrap_or_default(),
                l.t("Запланировать", "Schedule"),
                false,
            ),
            assignee: assignee::Assignee::new(
                &original,
                &self.profile.library,
                l.t("Ответственный", "Assignee"),
                win,
                cx,
            ),
            minutes: original["durationMinutes"].as_i64().unwrap_or(30),
            priority: original["priority"].as_str().unwrap_or("normal").to_owned(),
            stage,
            remove,
            original,
            error: None,
        };
        self.tasks.filters.dismiss();
        if remove {
            form.cancel.focus(win, cx);
        } else {
            form.title.focus_handle(cx).focus(win, cx);
        }
        self.tasks.editor = Some(form);
        cx.notify();
    }

    fn commit_task(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.save_task(false, win, cx)
    }

    fn save_task(&mut self, another: bool, win: &mut Window, cx: &mut Context<Self>) {
        let l = self.lang;
        let analyzing: std::collections::HashSet<_> =
            self.analysis_ids().map(str::to_owned).collect();
        let Some(form) = self.tasks.editor.as_mut() else {
            return;
        };
        if !form.can_save(cx) {
            return;
        }
        if (form.remove || !form.relations.unlinked.is_empty()) && self.archive.busy() {
            form.error = Some(
                l.t(
                    "Дождитесь окончания синхронизации.",
                    "Wait for sync to finish.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if form
            .id
            .as_ref()
            .is_some_and(|id| analyzing.contains(&id.entry))
            || form
                .recording
                .as_ref()
                .is_some_and(|r| analyzing.contains(&r.id))
        {
            form.error = Some(
                l.t(
                    "Дождитесь окончания обработки записи.",
                    "Wait for the recording to finish processing.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let task = if form.remove {
            None
        } else {
            match form.topic(l, cx) {
                Ok(topic) => Some(topic),
                Err(error) => {
                    form.error = Some(error.into());
                    cx.notify();
                    return;
                }
            }
        };
        if form
            .assistant_id
            .as_ref()
            .is_some_and(|id| !self.chat.has_proposal(id))
        {
            form.error = Some(
                l.t(
                    "Создание объектов отключено.",
                    "Object creation is disabled.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if (form.id.is_some() || form.recording.is_some())
            && form.assistant_id.is_none()
            && task.is_some()
            && let Err(error) = form.check_related_destination(&self.profile.library, l)
        {
            form.error = Some(error);
            cx.notify();
            return;
        }
        let change = form.id.as_ref().filter(|_| !form.remove).and_then(|id| {
            let (entry, i) = lookup(&self.profile.library, id, l).ok()?;
            let list = statuses(self.profile.library.settings(), l);
            let from = &list[status(&entry.objects[i], &list)].id;
            (from != &form.stage).then(|| (id.clone(), from.clone(), form.stage.clone()))
        });
        let result = if let Some(id) = &form.assistant_id {
            let Some(task) = task else {
                return;
            };
            resona_assistant::confirm_with_related(
                &mut self.profile.library,
                &task,
                &form.relations.created,
            )
            .map(|_| self.chat.created_proposal(id))
            .map_err(|error| error.to_string())
        } else if let Some(source) = &form.recording {
            let Some(task) = task else {
                return;
            };
            self.profile
                .library
                .add_recording_object_with_related(
                    &source.id,
                    source.revision,
                    source.segment,
                    task,
                    &form.relations.created,
                )
                .map_err(|error| error.to_string())
        } else if form.standalone() && !form.relations.created.is_empty() {
            let Some(task) = task else {
                return;
            };
            self.profile
                .library
                .create_object_with_related(task, &form.relations.created)
                .map(|_| ())
                .map_err(|error| error.to_string())
        } else if form.relations.created.is_empty() {
            save_checked(
                &mut self.profile.library,
                form.id.as_ref(),
                task,
                l,
                &form.relations.unlinked,
                &analyzing,
            )
        } else {
            super::model::save_checked_with_related(
                &mut self.profile.library,
                form.id.as_ref(),
                task,
                l,
                &form.relations.unlinked,
                &analyzing,
                &form.relations.created,
            )
        };
        if let Err(message) = result {
            form.error = Some(message);
            cx.notify();
            return;
        }
        // Start a completely fresh draft only after the local write succeeded.
        // Never repeat a recording attachment, assistant proposal or edit.
        if another && form.standalone() {
            let count = form.added + 1;
            self.open_task(None, false, win, cx);
            if let Some(next) = &mut self.tasks.editor {
                next.added = count;
            }
        } else {
            self.tasks.editor = None;
            if let Some((id, from, to)) = change {
                self.animate_task_status(&id, &from, &to);
            }
            self.focus.focus(win, cx);
            cx.notify();
        }
    }

    pub(crate) fn back_from_task(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self
            .tasks
            .editor
            .as_mut()
            .is_some_and(|f| f.tag_picker.handle_navigation(false, win, cx))
            || self.close_space_editor(win, cx)
            || self.close_task_assignee(win, cx)
            || self.close_task_schedule(win, cx)
        {
            return;
        }
        if let Some(form) = self.tasks.editor.as_mut()
            && form.picker.take().is_some()
        {
            cx.notify();
            return;
        }
        if let Some(relations) = self.task_relations_mut()
            && relations.kind_picker.handle_navigation(false, win, cx)
        {
            return;
        }
        if self
            .tasks
            .editor
            .as_ref()
            .is_some_and(|form| !form.remove && form.dirty(self, cx))
        {
            if let Some(form) = &mut self.tasks.editor {
                form.navigation_blocked = true;
            }
            cx.notify();
        } else {
            self.close_tasks_overlay(win, cx);
        }
    }

    pub fn tasks_overlay(&self, cx: &Context<Self>) -> Option<Div> {
        if self.tasks.spaces.editing() {
            return self.space_dialog(cx);
        }
        let form = self.tasks.editor.as_ref()?;
        let l = self.lang;
        let p = self.palette;
        let title = if form.remove {
            l.t("Удалить задачу", "Delete task")
        } else if form.id.is_some() {
            l.t("Изменить задачу", "Edit task")
        } else {
            l.t("Новая задача", "New task")
        };
        let mut modal =
            div()
                .id("edit-task")
                .role(Role::Dialog)
                .aria_label(title)
                .track_focus(&form.dialog)
                .tab_group()
                .tab_stop(false)
                .capture_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                    let key = &event.keystroke;
                    if key.key == "enter"
                        && key.modifiers.shift
                        && !event.is_held
                        && app.tasks.editor.as_ref().is_some_and(|f| {
                            f.standalone() && f.title.focus_handle(cx).is_focused(win)
                        })
                    {
                        win.prevent_default();
                        cx.stop_propagation();
                        app.save_task(true, win, cx);
                        return;
                    }
                    if key.key != "tab" {
                        return;
                    }
                    if app.tasks.editor.as_ref().is_some_and(|f| {
                        f.tag_picker.is_open() || f.relations.kind_picker.is_open()
                    }) {
                        return;
                    }
                    app.close_task_assignee(win, cx);
                    if app.task_schedule_tab(key.modifiers.shift, win, cx) {
                        win.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    let Some(form) = app.tasks.editor.as_mut() else {
                        return;
                    };
                    if form.picker.take().is_some() {
                        cx.notify();
                    }
                    // On collapse the pixels of the exiting body remain for
                    // a few frames. Keyboard traversal skips its controls now.
                    if !form.details && !form.remove {
                        let after = if form.id.is_some() {
                            &form.delete_button
                        } else {
                            &form.cancel
                        };
                        if !key.modifiers.shift && form.details_button.is_focused(win) {
                            after.focus(win, cx);
                            win.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                        if key.modifiers.shift && after.is_focused(win) {
                            form.details_button.focus(win, cx);
                            win.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                    }
                    let first = if form.remove {
                        form.cancel.clone()
                    } else {
                        form.title.focus_handle(cx)
                    };
                    let last = if form.can_save(cx) {
                        &form.save
                    } else {
                        &form.cancel
                    };
                    if event.keystroke.modifiers.shift {
                        if first.is_focused(win) {
                            last.focus(win, cx);
                        } else {
                            win.focus_prev(cx);
                        }
                    } else if last.is_focused(win) {
                        first.focus(win, cx);
                    } else {
                        win.focus_next(cx);
                    }
                    cx.stop_propagation();
                }))
                .flex()
                .flex_col()
                .gap(px(8.))
                .w(px(if form.remove { 440. } else { 514. }))
                .max_w_full()
                .max_h((self.profile.size.height - px(36.)).max(px(0.)))
                .p(px(18.))
                .rounded(px(18.))
                .bg(p.card)
                .shadow(p.floating_shadow());
        if form.remove {
            let name = string(&form.original, "title");
            let question = if l == Language::Ru {
                format!("Удалить задачу «{name}»?")
            } else {
                format!("Delete “{name}”?")
            };
            modal = modal
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(crate::scrollbar::vertical(
                    "task-delete-scroll",
                    div().max_h(px(180.)).mr(-crate::scrollbar::GUTTER),
                    div()
                        .id("task-delete-message")
                        .pr(crate::scrollbar::GUTTER)
                        .child(question),
                    p.ink,
                ));
        } else {
            let properties = div()
                .flex()
                .flex_none()
                .gap(px(8.))
                .child(self.task_select(form, Choice::Status, cx))
                .child(self.task_select(form, Choice::Priority, cx));
            let name = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .h(px(ACTION_HEIGHT))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .text_size(px(18.))
                        .line_height(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(form.title.clone()),
                )
                .child(self.appearance.observe("task-properties", properties));
            modal = modal.child(name).child(
                self.object_scroll_area(
                    "task-form",
                    &form.scroll,
                    self.appearance
                        .observe("task-body", self.task_fields(form, cx)),
                ),
            );
            if form.navigation_blocked && form.dirty(self, cx) {
                modal = modal.child(
                    div()
                        .id("task-navigation-warning")
                        .role(Role::Status)
                        .text_color(p.muted)
                        .child(l.t(
                            "Сначала сохраните изменения или отмените их.",
                            "Save or cancel your changes first.",
                        )),
                );
            }
        }
        if let Some(message) = &form.error {
            modal = modal.child(div().text_color(rgb(0xcf293b)).child(message.clone()));
        }
        let cancel = l.t("Отмена", "Cancel");
        let delete = l.t("Удалить", "Delete");
        let action = if form.remove {
            delete
        } else if form.id.is_none() {
            l.t("Добавить", "Add")
        } else {
            l.t("Сохранить", "Save")
        };
        let another = l.t("Добавить ещё", "Add another");
        let valid = form.can_save(cx);
        let summary = if !form.remove && !form.details && form.added == 0 {
            let mut labels: Vec<_> = assignee::task_tags(
                form.tags.read(cx).value(),
                form.description.read(cx).value(),
            )
            .into_iter()
            .map(|name| format!("#{name}"))
            .collect();
            let person = form.assignee.name(&form.relations);
            if !person.is_empty() {
                labels.insert(0, format!("@{person}"));
            }
            labels.join("  ")
        } else {
            String::new()
        };
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .when(form.added > 0, |row| {
                row.child(
                    div()
                        .id("task-count")
                        .role(Role::Status)
                        .flex()
                        .items_center()
                        .h(px(ACTION_HEIGHT))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(format!("{} {}", l.t("Добавлено", "Added"), form.added)),
                )
            })
            .when(form.id.is_some() && !form.remove, |d| {
                d.child(
                    p.danger_secondary(p.control("delete-task", delete), true)
                        .track_focus(&form.delete_button)
                        .h(px(ACTION_HEIGHT))
                        .w(px(ACTION_HEIGHT))
                        .flex_none()
                        .tooltip(crate::appearance::hint(delete, p))
                        .child(icon(include_bytes!("../../art/Trash2.svg"), 16.))
                        .on_click(cx.listener(|app, _, win, cx| {
                            if let Some(form) = &mut app.tasks.editor {
                                form.remove = true;
                                form.cancel.focus(win, cx);
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                div()
                    .id("task-summary")
                    .flex()
                    .items_center()
                    .h(px(ACTION_HEIGHT))
                    .flex_1()
                    .min_w_0()
                    .when(!summary.is_empty(), |d| {
                        d.text_size(px(12.))
                            .text_color(p.muted)
                            .tooltip(crate::appearance::hint(summary.clone(), p))
                            .child(div().min_w_0().truncate().child(summary))
                    }),
            )
            .child(
                p.button("cancel-task", cancel)
                    .track_focus(&form.cancel)
                    .h(px(ACTION_HEIGHT))
                    .px(px(12.))
                    .child(cancel)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_tasks_overlay(win, cx);
                    })),
            )
            .when(form.standalone(), |row| {
                row.child(
                    p.secondary_action(p.control("add-another-task", another), valid)
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .child(another)
                        .tooltip(crate::appearance::hint(
                            l.t(
                                "Добавить и начать следующую · Shift + Enter",
                                "Add and start the next task · Shift + Enter",
                            ),
                            p,
                        ))
                        .when(valid, |b| {
                            b.on_click(cx.listener(|app, _, win, cx| app.save_task(true, win, cx)))
                        }),
                )
            })
            .child(
                p.primary(p.control("save-task", action), valid)
                    .track_focus(&form.save)
                    .h(px(ACTION_HEIGHT))
                    .px(px(12.))
                    .child(action)
                    .when(valid, |b| {
                        b.on_click(cx.listener(|app, _, win, cx| app.commit_task(win, cx)))
                    }),
            );
        #[cfg(test)]
        let actions = self.appearance.observe("task-actions", actions);
        modal = modal.child(actions);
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
                .p(px(18.))
                .child(self.palette.enter("tasks-editor-dialog", modal, 200)),
        )
    }

    fn task_select(&self, form: &Form, kind: Choice, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let (id, label, glyph, options, value): (
            _,
            _,
            &'static [u8],
            Vec<(String, SharedString)>,
            _,
        ) = match kind {
            Choice::Status => (
                "task-status",
                l.t("Статус", "Status"),
                stage_icon(&form.stage),
                statuses(self.profile.library.settings(), l)
                    .into_iter()
                    .map(|stage| (stage.id, stage.label.into()))
                    .collect(),
                form.stage.clone(),
            ),
            Choice::Duration => (
                "task-duration",
                l.t("Длительность", "Duration"),
                include_bytes!("Clock3.svg"),
                DURATIONS
                    .into_iter()
                    .map(|n| (n.to_string(), format!("{n} {}", l.t("мин", "min")).into()))
                    .collect(),
                form.minutes.to_string(),
            ),
            Choice::Priority => (
                "task-priority",
                l.t("Приоритет", "Priority"),
                include_bytes!("Flag.svg"),
                [
                    ("high", l.t("Высокий", "High")),
                    ("raised", l.t("Повышенный", "Elevated")),
                    ("normal", l.t("Обычный", "Normal")),
                    ("low", l.t("Низкий", "Low")),
                ]
                .into_iter()
                .map(|(key, name)| (key.to_owned(), name.into()))
                .collect(),
                form.priority.clone(),
            ),
        };
        let selected = options
            .iter()
            .position(|(key, _)| key == &value)
            .unwrap_or_default();
        let (keys, labels): (Vec<_>, _) = options.into_iter().unzip();
        let p = self.palette;
        let face = match kind {
            Choice::Duration => crate::picker::SelectFace::Labeled(glyph),
            Choice::Status => crate::picker::SelectFace::Icon(glyph, self.stage_tone(&form.stage)),
            Choice::Priority => crate::picker::SelectFace::Icon(
                glyph,
                match form.priority.as_str() {
                    "high" => rgb(if p.ink.l > 0.5 { 0xff737e } else { 0xbc293b }).into(),
                    "raised" => rgb(if p.ink.l > 0.5 { 0xffb161 } else { 0xa1510c }).into(),
                    "low" => rgb(if p.ink.l > 0.5 { 0x7dbaff } else { 0x2764a4 }).into(),
                    _ => p.muted,
                },
            ),
        };
        self.select_field_with_face(
            Select {
                id,
                title: label,
                labels,
                selected,
                open: (form.picker == Some(kind)).then_some(&form.cursor),
                disabled: false,
                menu_width: if kind == Choice::Status { 224. } else { 170. },
            },
            face,
            |app| app.tasks.editor.as_mut().map(|form| &mut form.cursor),
            move |app, shown| {
                if let Some(form) = &mut app.tasks.editor {
                    if shown {
                        form.when.dismiss();
                        form.picker = Some(kind);
                    } else if form.picker == Some(kind) {
                        form.picker = None;
                    }
                }
            },
            move |app, index, cx| {
                let Some(form) = &mut app.tasks.editor else {
                    return;
                };
                match kind {
                    Choice::Status => form.stage.clone_from(&keys[index]),
                    Choice::Duration => form.minutes = DURATIONS[index],
                    Choice::Priority => form.priority.clone_from(&keys[index]),
                }
                form.picker = None;
                cx.notify();
            },
            cx,
        )
        .when(kind != Choice::Duration, |d| d.w(px(ACTION_HEIGHT)))
    }

    fn task_fields(&self, form: &Form, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let row = || {
            div()
                .flex()
                .flex_none()
                .min_w_0()
                .items_center()
                .gap(px(8.))
        };
        let field = |e: &Entity<Editor>, glyph: Option<&'static [u8]>| {
            row()
                .h(px(ACTION_HEIGHT))
                .rounded(px(9.))
                .px(px(10.))
                .bg(p.panel)
                .when_some(glyph, |d, bytes| {
                    d.child(icon(bytes, 15.).text_color(p.muted))
                })
                .child(div().h_full().flex_1().min_w_0().child(e.clone()))
        };
        let more = self.lang.t("Детали", "Details");
        let progress = form.disclosure.frame(form.details);
        let date = self.task_schedule(form, cx);
        let duration = self.task_select(form, Choice::Duration, cx);
        let timing = row()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .max_w(px(schedule::TRIGGER_WIDTH))
                    .child(date),
            )
            .child(div().flex_none().w(px(116.)).child(duration))
            .child(
                p.button("task-details", more)
                    .track_focus(&form.details_button)
                    .aria_expanded(form.details)
                    .ml_auto()
                    .flex_none()
                    .h(px(ACTION_HEIGHT))
                    .px(px(8.))
                    .text_color(if form.details { p.ink } else { p.muted })
                    .when(form.details, |d| d.bg(p.active))
                    .child(more)
                    .child(
                        icon(include_bytes!("../../art/ChevronDown.svg"), 14.).with_transformation(
                            Transformation::rotate(percentage(progress.unwrap_or(0.) * 0.5)),
                        ),
                    )
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_task_assignee(win, cx);
                        if let Some(form) = &mut app.tasks.editor {
                            form.picker = None;
                            form.when.dismiss();
                            form.relations.hide_choices();
                            form.tag_picker.dismiss();
                            form.disclosure.change(form.details);
                            form.details = !form.details;
                            form.details_button.focus(win, cx);
                            if !form.details {
                                form.scroll.set_offset(Point::default());
                            }
                            cx.notify();
                        }
                    })),
            );
        let body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .when_some(progress, |body, amount| {
                body.child(
                    div()
                        .flex_none()
                        .h(px(ACTION_HEIGHT + 8.) * amount)
                        .overflow_hidden()
                        .opacity(amount)
                        .child(if form.details {
                            field(&form.aliases, None)
                        } else {
                            div()
                                .h(px(ACTION_HEIGHT))
                                .px(px(10.))
                                .rounded(px(9.))
                                .bg(p.panel)
                                .flex()
                                .items_center()
                                .text_color(p.muted)
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .child(form.aliases.read(cx).value().to_owned()),
                                )
                        }),
                )
            })
            .child(
                div()
                    .flex_none()
                    .min_w_0()
                    .rounded(px(9.))
                    .bg(p.panel)
                    .line_height(px(20.))
                    .child(form.description.clone()),
            )
            .child(self.appearance.observe("task-timing", timing.mt(px(8.))));
        let Some(amount) = progress else { return body };
        let tag_field = row()
            .h(px(ACTION_HEIGHT))
            .pl(px(10.))
            .rounded(px(9.))
            .bg(p.panel)
            .child(icon(include_bytes!("Hash.svg"), 15.).text_color(p.muted))
            .child(div().min_w_0().h_full().flex_1().child(form.tags.clone()))
            .when(!form.tag_names.is_empty(), |d| {
                d.child(self.known_tag_picker(
                    "task-tags",
                    &form.tags,
                    &form.tag_names,
                    &form.tag_picker,
                    |app| app.tasks.editor.as_mut().map(|f| &mut f.tag_picker),
                    |app| app.tasks.editor.as_ref().map(|f| &f.tags),
                    cx,
                ))
            });
        let mut extra = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(8.))
            .pt(px(8.))
            .child(
                row()
                    .child(div().min_w_0().flex_1().child(tag_field))
                    .child(div().min_w_0().flex_1().child(self.task_assignee(form, cx))),
            );
        if self.profile.library.settings()["showObjects"] == true {
            extra = extra.child(self.task_relations(&form.relations, cx));
        }
        body.child(form.disclosure.body(
            self.appearance.observe("task-extra", extra),
            amount,
            !form.details,
        ))
    }
}
