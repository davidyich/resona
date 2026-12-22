use super::*;
use resona_assistant::Result;
use resona_library::objects::{RelationEdit, UnlinkRelation};
use resona_library::{Error, Library, normalize_topic_text, objects::CatalogType};

pub(super) const NEW_KIND: &str = "custom-new";

pub(crate) fn save_with_links(
    lib: &mut Library,
    id: &str,
    revision: i64,
    topic: Value,
    pairs: &[UnlinkRelation],
    analyzing: &HashSet<String>,
    new_types: &[Value],
) -> resona_library::Result<()> {
    if analyzing.contains(id) {
        return Err(Error::Changed);
    }
    if pairs.is_empty() && new_types.is_empty() {
        return lib.save_object(id, revision, topic);
    }
    let entry = lib.get(id).ok_or(Error::Changed)?;
    let mut objects = entry.objects.clone();
    let item = objects
        .iter_mut()
        .find(|t| t["id"] == topic["id"])
        .ok_or(Error::Changed)?;
    let mut patch = json!({});
    if extra(entry, "objectRecord") == true {
        patch["title"] = topic["title"].clone();
    }
    *item = topic;
    patch["objects"] = objects.into();
    lib.unlink_relations(
        pairs,
        analyzing,
        Some(RelationEdit::Update {
            id,
            revision,
            patch,
            new_types,
        }),
    )
}

impl Form {
    pub(super) fn custom_key(&self, cx: &App) -> String {
        format!(
            "custom:{}",
            normalize_topic_text(self.custom_name.read(cx).value())
        )
    }

    pub(super) fn valid(&self, catalog: &[CatalogType], cx: &App) -> bool {
        let title = self.title.read(cx).value().trim();
        if title.is_empty()
            && (self.kind != "task" || self.description.read(cx).value().trim().is_empty())
        {
            return false;
        }
        let limit = self.original.as_ref().map_or(240, |t| {
            string(&t.topic["title"]).encode_utf16().count().max(240)
        });
        if title.encode_utf16().count() > limit
            || self.description.read(cx).value().encode_utf16().count() > 3000
        {
            return false;
        }
        let aliases = aliases(self.aliases.read(cx).value().split(','), title);
        if aliases.len() > 32 || aliases.iter().any(|a| a.encode_utf16().count() > 240) {
            return false;
        }
        if self.kind == NEW_KIND {
            let name = self.custom_name.read(cx).value().trim();
            let description = self.type_description.read(cx).value().trim();
            let key = self.custom_key(cx);
            if name.is_empty()
                || name.encode_utf16().count() > 60
                || (!catalog.iter().any(|t| t.key == key)
                    && (description.is_empty() || description.encode_utf16().count() > 500))
            {
                return false;
            }
        }
        if self.kind == "link" {
            return resona_library::topic_valid(
                &json!({"id":"draft","title":title,"at":0,"type":"link","url":self.url.read(cx).value().trim()}),
            );
        }
        true
    }

    pub(super) fn record_draft(&self, cx: &App) -> Value {
        let title = self.title.read(cx).value();
        json!({"title":title,"description":self.description.read(cx).value(),
            "related":self.relations.related,"aliases":aliases(self.aliases.read(cx).value().split(','),title),
            "created":self.relations.created})
    }

    fn destination(&self) -> Option<(&str, i64)> {
        self.original
            .as_ref()
            .map(|t| (t.entry.as_str(), t.revision))
            .or_else(|| self.recording.as_ref().map(|r| (r.id.as_str(), r.revision)))
    }

    pub(super) fn locked(&self, app: &Resona) -> bool {
        let lib = &app.profile.library;
        !lib.is_writable()
            || (!self.relations.unlinked.is_empty() && app.archive.busy())
            || self
                .proposal
                .as_ref()
                .is_some_and(|id| !app.chat.has_proposal(id))
            || self.destination().is_some_and(|(id, revision)| {
                app.is_analyzing(id)
                    || lib.get(id).is_none_or(|entry| {
                        entry.updated_at != revision
                            || matches!(
                                entry.status.as_str(),
                                "recording" | "processing" | "importing"
                            )
                    })
            })
    }

    pub(super) fn persist(
        &self,
        lib: &mut Library,
        lang: Language,
        analyzing: &HashSet<String>,
        cx: &App,
    ) -> Result<()> {
        let catalog = type_catalog(lib);
        if !self.valid(&catalog, cx) {
            return Err(Error::InvalidEntry.into());
        }
        if let Some(draft) = &self.graph_draft
            && self.relations.related.contains(&draft.source)
            && !groups(lib).iter().any(|group| {
                group
                    .occurrences
                    .iter()
                    .any(|item| item.id() == draft.source)
            })
        {
            return Err(Error::Changed.into());
        }
        let mut title = self.title.read(cx).value().trim();
        if title.is_empty() {
            title = lang.t("Новая задача", "New task")
        }
        let mut topic = self
            .original
            .as_ref()
            .map(|t| t.topic.clone())
            .unwrap_or_else(|| {
                let id = self.graph_draft.as_ref().map_or_else(
                    || Uuid::new_v4().to_string(),
                    |draft| draft.placement.id.clone(),
                );
                json!({"id":id,"at":0})
            });
        topic["title"] = title.into();
        if let Some(id) = &self.proposal {
            topic["id"] = id.clone().into();
        }
        topic["origin"] = "manual".into();
        if self.kind == "task" && self.original.is_none() {
            let status = self
                .graph_draft
                .as_ref()
                .map_or("todo", |draft| draft.task_status.as_str());
            if !matches!(status, "todo" | "active" | "done")
                && !list(&lib.settings()["taskStatuses"])
                    .iter()
                    .any(|option| option["id"] == status)
            {
                return Err(Error::Changed.into());
            }
            topic["done"] = (status == "done").into();
            if self.graph_draft.is_some() {
                topic["status"] = status.into();
                if !matches!(status, "todo" | "done") {
                    topic["inProgress"] = true.into();
                }
            }
        }
        let mut new_type = None;
        if self.kind.starts_with("custom:") || self.kind == NEW_KIND {
            let key = if self.kind == NEW_KIND {
                self.custom_key(cx)
            } else {
                self.kind.clone()
            };
            let name = if let Some(item) = catalog.iter().find(|t| t.key == key) {
                item.label.clone()
            } else if self.kind == NEW_KIND {
                let name = self
                    .custom_name
                    .read(cx)
                    .value()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let description = self.type_description.read(cx).value().trim();
                new_type = Some(
                    json!({"kind":"save","name":name,"description":description,"icon":"Shapes","color":"accent"}),
                );
                name
            } else {
                return Err(Error::Changed.into());
            };
            topic["type"] = "custom".into();
            topic["customType"] = name.into();
        } else {
            topic["type"] = self.kind.as_str().into();
            remove_field(&mut topic, "customType");
        }
        if self.kind == "link" {
            topic["url"] = self.url.read(cx).value().trim().into()
        } else {
            remove_field(&mut topic, "url")
        }
        let description = self.description.read(cx).value().trim();
        if description.is_empty() {
            remove_field(&mut topic, "description")
        } else {
            topic["description"] = description.into()
        }
        for (key, values) in [
            (
                "aliases",
                aliases(self.aliases.read(cx).value().split(','), title)
                    .into_iter()
                    .map(Value::String)
                    .collect::<Vec<_>>(),
            ),
            (
                "related",
                self.relations
                    .related
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        ] {
            if values.is_empty() {
                remove_field(&mut topic, key)
            } else {
                topic[key] = values.into()
            }
        }
        if !resona_library::topic_valid(&topic) {
            return Err(Error::InvalidEntry.into());
        }
        let previous = list(&lib.settings()["topicStyles"]).to_vec();
        if self.original.is_none()
            && let Some(style) = &new_type
        {
            lib.change_topic_type(style, lib.revision(), &HashSet::new())?;
        }
        let write = || -> Result<()> {
            if self.proposal.is_some() {
                resona_assistant::confirm_with_related(lib, &topic, &self.relations.created)?;
                return Ok(());
            }
            if self.original.is_none() && self.recording.is_none() {
                lib.create_object_with_related(topic, &self.relations.created)?;
                return Ok(());
            }
            let mut existing = HashSet::new();
            if !self.relations.created.is_empty() {
                existing.extend(
                    lib.entries()
                        .into_iter()
                        .flat_map(|e| &e.objects)
                        .map(|o| string(&o["id"]).to_owned()),
                );
            }
            for draft in self
                .relations
                .created
                .iter()
                .filter(|v| self.relations.related.iter().any(|id| v["id"] == *id))
            {
                // A failed parent write must not duplicate a relation on retry.
                if existing.insert(string(&draft["id"]).to_owned()) {
                    lib.create_object(draft.clone())?;
                }
            }
            if let Some(t) = &self.original {
                save_with_links(
                    lib,
                    &t.entry,
                    t.revision,
                    topic,
                    &self.relations.unlinked,
                    analyzing,
                    new_type.as_slice(),
                )?;
            } else if let Some(r) = &self.recording {
                lib.add_recording_object(&r.id, r.revision, r.index, topic)?;
            }
            Ok(())
        };
        let result = write();
        if result.is_err() && self.original.is_none() && new_type.is_some() {
            lib.update_settings(json!({"topicStyles":previous}))?;
        }
        result
    }
}

impl Resona {
    pub(super) fn choose_object_kind(
        &mut self,
        kind: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return;
        };
        if edit.original.is_none() && edit.graph_draft.is_none() && kind == "task" {
            let mut draft = edit.record_draft(cx);
            if let Some(id) = edit.proposal.clone() {
                draft["type"] = "task".into();
                draft["at"] = 0.into();
                draft["id"] = id.clone().into();
                draft["origin"] = "manual".into();
                self.review_assistant_task(&id, draft, win, cx);
                if self.tasks.has_editor() {
                    self.objects.dismiss();
                }
                return;
            }
            let record = edit
                .recording
                .as_ref()
                .map(|r| (r.id.clone(), r.revision, r.index));
            self.task_from_object(
                record
                    .as_ref()
                    .map(|(id, rev, index)| (id.as_str(), *rev, *index)),
                draft,
                win,
                cx,
            );
            if self.tasks.has_editor() {
                self.objects.dismiss()
            }
        } else {
            edit.kind = kind.into();
            edit.kind_picker.dismiss();
            if let Some(draft) = &mut edit.graph_draft {
                draft.status_picker.dismiss();
            }
            if kind == NEW_KIND {
                edit.custom_name.focus_handle(cx).focus(win, cx);
            }
        }
        cx.notify();
    }
}
