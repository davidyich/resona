use super::*;

/// A recording can reference another entry's topic without copying it. Resolve
/// these references once per revision, preserving the order of objectLinks.
#[derive(Default)]
pub(in crate::objects) struct Catalog {
    choices: bool,
    linked: Vec<(String, String, Value)>,
}

impl Catalog {
    pub(in crate::objects) fn load(lib: &resona_library::Library, entry: &Entry) -> Self {
        let mut available = false;
        let mut targets = std::collections::HashMap::new();
        for group in groups(lib) {
            let local = group.occurrences.iter().find(|o| o.entry.id == entry.id);
            if let Some(item) = local.filter(|o| o.reference) {
                targets.insert(
                    item.id(),
                    (
                        group.primary.entry.id.clone(),
                        group.primary.id().to_owned(),
                        item.to_topic(),
                    ),
                );
            } else if local.is_none()
                && !matches!(string(&group.primary.topic["type"]), "file" | "link")
            {
                available = true;
            }
        }
        let linked = list(extra(entry, "objectLinks"))
            .iter()
            .filter_map(|link| targets.remove(string(&link["topicId"])))
            .collect();
        Self {
            choices: available,
            linked,
        }
    }
}

impl Resona {
    pub fn recording_object_add(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let settings = self.profile.library.settings();
        let objects = settings["showObjects"] == true;
        let locked = self.is_analyzing(&entry.id)
            || !self.profile.library.is_writable()
            || matches!(
                entry.status.as_str(),
                "recording" | "processing" | "importing"
            );
        let mut actions = div()
            .id("recording-object-actions")
            .flex_none()
            .flex()
            .gap(px(4.))
            .items_center();
        if entry.kind == "dictation" || extra(entry, "objectRecord") == true {
            return actions;
        }
        let button = |id: &'static str, label: &'static str, glyph: &'static [u8]| {
            p.button(id, label)
                .size(px(34.))
                .tooltip(crate::appearance::hint(label, p))
                .child(icon(glyph, 17.).text_color(p.muted))
                .when(locked, |d| d.opacity(0.5).tab_stop(false).cursor_default())
        };
        if self.objects.review.recording.choices {
            let entry_id = entry.id.clone();
            let revision = entry.updated_at;
            actions = actions.child(
                button(
                    "link-object",
                    l.t("Связать с объектом", "Link to object"),
                    symbol("Link2"),
                )
                .when(!locked, |d| {
                    d.on_click(cx.listener(move |app, _, win, cx| {
                        let query = input(String::new(), l.t("Найти объект", "Find an object"), cx);
                        query.focus_handle(cx).focus(win, cx);
                        app.objects.dialog = Some(Dialog::Link(entry_id.clone(), revision, query));
                        cx.notify()
                    }))
                }),
            );
        }
        if !objects {
            let id = entry.id.clone();
            actions = actions.child(
                button(
                    "recording-link",
                    l.t("Добавить веб-ссылку", "Add web link"),
                    symbol("Link2"),
                )
                .when(!locked, |d| {
                    d.on_click(cx.listener(move |app, _, win, cx| {
                        app.new_recording_object(&id, None, "link", win, cx)
                    }))
                }),
            );
        }
        if objects || settings["showTasks"] != false {
            let id = entry.id.clone();
            let label = if objects {
                l.t("Добавить объект", "Add object")
            } else {
                l.t("Добавить задачу", "Add task")
            };
            actions = actions.child(
                button(
                    "recording-object",
                    label,
                    include_bytes!("../../../art/Plus.svg"),
                )
                .when(!locked, |d| {
                    d.on_click(cx.listener(move |app, _, win, cx| {
                        app.new_recording_object(
                            &id,
                            None,
                            if objects { "term" } else { "task" },
                            win,
                            cx,
                        )
                    }))
                }),
            );
        }
        actions
    }

    pub fn recording_objects(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        if entry.kind == "dictation" || extra(entry, "objectRecord") == true {
            return div();
        }
        let settings = self.profile.library.settings();
        let (p, l) = (self.palette, self.lang);
        let mut tags = div().flex().flex_wrap().gap(px(8.)).items_start();
        let linked = &self.objects.review.recording.linked;
        let topics = entry
            .objects
            .iter()
            .filter(|o| topic_enabled(settings, o) || o["file"].is_object() || o["url"].is_string())
            .map(|o| (o, None))
            .chain(
                linked
                    .iter()
                    .map(|(entry, id, topic)| (topic, Some((entry, id)))),
            );
        let mut empty = true;
        for (i, (topic, reference)) in topics.enumerate() {
            empty = false;
            let name = string(&topic["title"]).to_owned();
            let linked = reference.is_some();
            let task = !linked && topic["type"] == "task";
            let mut tag = div()
                .id(("attached", i))
                .group("attached")
                .flex()
                .min_w_0()
                .max_w_full()
                .items_center()
                .gap(px(6.))
                .py(px(4.))
                .px(px(8.))
                .rounded(px(10.))
                .bg(p.panel)
                .hover(|s| s.bg(p.secondary))
                .when(task, |d| {
                    d.child(self.object_task_checkbox(entry, topic, i, cx))
                })
                .when(!task, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .flex()
                            .w(px(20.))
                            .h(px(28.))
                            .items_center()
                            .justify_center()
                            .child(self.object_symbol(topic, 16.)),
                    )
                });
            let (source, id) = reference.map_or_else(
                || (entry.id.clone(), string(&topic["id"]).to_owned()),
                |(source, id)| (source.clone(), id.clone()),
            );
            tag = tag.child(
                p.control(("open-recording-object", i), name.clone())
                    .min_w_0()
                    .min_h(px(30.))
                    .gap(px(0.))
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .max_w_full()
                            .font_weight(FontWeight::MEDIUM)
                            .when(topic["done"] == true, |d| d.text_color(p.muted))
                            .child(name),
                    )
                    .when(linked, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(l.t("Связано", "Linked")),
                        )
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if task {
                            app.edit_task_by_id(&source, &id, win, cx)
                        } else {
                            app.open_object(&source, &id, cx)
                        }
                    })),
            );
            let channel = topic["channel"].as_str().map(str::to_owned);
            let mut actions = div().flex().items_center().flex_none();
            if let Some(at) = source_time(topic, entry)
                && let Some(row) = segment_index(&entry.segments, at, channel.as_deref())
            {
                let id = entry.id.clone();
                let time = crate::player::time(at);
                let label = format!("{} · {}", time, entry.segments[row].text);
                actions = actions.child(
                    p.button(("attached-time", i), label.clone())
                        .tooltip(crate::appearance::hint(label, p))
                        .h(px(28.))
                        .px(px(4.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.muted)
                        .child(time)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.show_source(id.clone(), Some(at), channel.as_deref(), cx)
                        })),
                );
            }
            let target = Target::new(entry, topic);
            let locked = !self.profile.library.is_writable()
                || self.is_analyzing(&entry.id)
                || matches!(
                    entry.status.as_str(),
                    "recording" | "processing" | "importing"
                );
            let label = if linked {
                l.t("Отвязать от записи", "Unlink from recording")
            } else if task {
                l.t("Удалить задачу", "Delete task")
            } else {
                l.t("Удалить объект", "Delete object")
            };
            actions = actions.child(
                p.button(("remove-recording-object", i), label)
                    .size(px(32.))
                    .tooltip(crate::appearance::hint(label, p))
                    .opacity(0.)
                    .group_hover("attached", |d| d.opacity(1.))
                    .focus(|d| d.opacity(1.))
                    .child(
                        icon(
                            if linked {
                                icons::UNLINK
                            } else {
                                include_bytes!("../../../art/Trash2.svg")
                            },
                            14.,
                        )
                        .text_color(p.muted),
                    )
                    .when(locked, |d| d.tab_stop(false).cursor_default())
                    .when(!locked, |d| {
                        d.on_click(cx.listener(move |app, _, _, cx| {
                            if linked {
                                if let Err(e) = app.profile.library.link_object(
                                    &target.entry,
                                    target.revision,
                                    target.id(),
                                    false,
                                ) {
                                    app.object_error(e)
                                }
                            } else {
                                app.objects.dialog = Some(Dialog::Delete(target.clone()));
                            }
                            cx.notify()
                        }))
                    }),
            );
            tags = tags.child(tag.child(actions));
        }
        if empty && self.objects.review.rows.is_empty() {
            tags = tags.child(div().text_color(p.muted).child(
                if settings["showObjects"] == true {
                    l.t(
                        "Добавьте объект вручную или запустите анализ записи с ИИ.",
                        "Add an object or run AI analysis.",
                    )
                } else {
                    l.t(
                        "Добавьте задачу вручную или запустите анализ записи с ИИ.",
                        "Add a task or analyze the recording with AI.",
                    )
                },
            ));
        }
        self.appearance.observe("recording-objects", tags)
    }
}
