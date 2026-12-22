use crate::{
    Document, Locale, Model, Result, context::Visibility, len, list, prefix, string,
    task_tags::TaskTags,
};
use resona_library::{Entry, Library, normalize_topic_text, topic_valid};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub fn document(value: &Value) -> Option<Document> {
    let name = value["name"].as_str()?.trim();
    let content = value["content"].as_str()?;
    if !(4..=203).contains(&len(name))
        || !name.to_ascii_lowercase().ends_with(".md")
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| c < ' ')
        || content.trim().is_empty()
        || len(content) > 64000
    {
        return None;
    }
    let mut title = value["title"]
        .as_str()
        .map(|t| prefix(t.trim(), 240))
        .unwrap_or_else(|| name[..name.len() - 3].into());
    if title.is_empty() {
        title = name.to_owned()
    }
    Some(Document {
        name: name.to_owned(),
        title,
        content: content.into(),
    })
}

pub(crate) fn proposal(v: &Value, visibility: Visibility, task_tags: &TaskTags) -> Option<Value> {
    let kind = string(&v["type"]);
    let text = |key: &str, n: usize| prefix(string(&v[key]).trim(), n);
    let title = text("title", 240);
    if title.is_empty()
        || !matches!(
            kind,
            "person" | "project" | "term" | "fact" | "task" | "custom"
        )
        || !visibility.allows(kind)
    {
        return None;
    }
    let mut result =
        json!({"id":Uuid::new_v4().to_string(),"title":title,"type":kind,"at":0,"origin":"manual"});
    if kind == "custom" {
        result["customType"] = text("customType", 60).into()
    }
    let description = text("description", 3000);
    if !description.is_empty() {
        result["description"] = description.into()
    }
    if kind == "task" {
        let assignee = text("assignee", 120);
        if !assignee.is_empty() {
            result["assignee"] = assignee.into()
        }
        if matches!(string(&v["priority"]), "low" | "normal" | "raised" | "high") {
            result["priority"] = v["priority"].clone()
        }
        if let Some(ts) = v["scheduledAt"]
            .as_i64()
            .filter(|n| n.unsigned_abs() <= 253402300799999)
        {
            result["scheduledAt"] = ts.into()
        }
        if matches!(
            v["durationMinutes"].as_u64(),
            Some(15 | 30 | 45 | 60 | 90 | 120 | 180 | 240)
        ) {
            result["durationMinutes"] = v["durationMinutes"].clone()
        }
        let tags = task_tags.for_task(v);
        if !tags.is_empty() {
            result["tags"] = tags.into()
        }
    }
    topic_valid(&result).then_some(result)
}

pub(crate) fn type_key(v: &Value) -> String {
    if v["type"] == "custom" {
        format!("custom:{}", normalize_topic_text(string(&v["customType"])))
    } else {
        string(&v["type"]).to_owned()
    }
}
fn key(v: &Value, title: &str) -> (String, String) {
    let title = normalize_topic_text(title);
    if v["type"] == "task"
        && v["origin"] == "manual"
        && matches!(title.as_str(), "новая задача" | "new task")
    {
        return ("untitled".into(), string(&v["id"]).to_owned());
    }
    (type_key(v), title)
}

#[derive(Clone, Debug)]
pub struct CreatedItem {
    pub entry_id: String,
    pub object_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub created: bool,
}

/// A locally authorized creation request. The model cannot select IDs,
/// destinations, existing records to edit, or fields outside the schema.
#[derive(Clone, Debug)]
pub struct CreationBatch {
    root: PathBuf,
    entries: Vec<Entry>,
}

pub(crate) fn creation_enabled(settings: &Value, kind: &str) -> bool {
    match kind {
        "note" => settings["voiceNotesEnabled"] != false,
        "meeting" => settings["meetingsEnabled"] != false,
        "task" | "person" | "project" | "term" | "fact" | "custom" => {
            // objectMode controls extraction from transcripts. An explicit
            // chat command still respects the visibility of the destination.
            Visibility::from_settings(settings).allows(kind)
        }
        _ => false,
    }
}

fn creation_kind(entry: &Entry) -> &str {
    entry
        .objects
        .first()
        .map_or(entry.kind.as_str(), |topic| string(&topic["type"]))
}

fn creation_key(entry: &Entry) -> (String, String) {
    entry.objects.first().map_or_else(
        || (entry.kind.clone(), normalize_topic_text(&entry.title)),
        |topic| (type_key(topic), normalize_topic_text(&entry.title)),
    )
}

fn created_item(entry: &Entry, created: bool) -> CreatedItem {
    CreatedItem {
        entry_id: entry.id.clone(),
        object_id: entry.objects.first().map(|o| string(&o["id"]).to_owned()),
        kind: creation_kind(entry).into(),
        title: entry.title.clone(),
        created,
    }
}

impl CreationBatch {
    pub(crate) fn prepare(
        root: &Path,
        items: &[Value],
        visibility: Visibility,
        task_tags: &TaskTags,
    ) -> Option<Self> {
        let mut entries = Vec::with_capacity(items.len());
        let mut seen = HashSet::new();
        for item in items {
            let kind = string(&item["type"]);
            let title = string(&item["title"]).trim();
            if title.is_empty() || len(title) > 240 || title.chars().any(char::is_control) {
                return None;
            }
            let is_recording = matches!(kind, "note" | "meeting");
            let mut entry = Entry::new(if is_recording { kind } else { "note" }, title);
            entry.status = "ready".into();
            entry.extra.insert("source".into(), "".into());
            if is_recording {
                entry.notes = prefix(string(&item["description"]).trim(), 3000);
            } else {
                let topic = proposal(item, visibility, task_tags)?;
                entry.extra.insert("objectRecord".into(), true.into());
                entry.objects.push(topic);
            }
            entry.validate().ok()?;
            if !seen.insert(creation_key(&entry)) {
                return None;
            }
            entries.push(entry);
        }
        Some(Self {
            root: root.into(),
            entries,
        })
    }

    pub fn apply(&self, lib: &mut Library) -> Result<Vec<CreatedItem>> {
        let settings = lib.settings();
        let lang = Locale::from_settings(settings);
        if lib.root() != self.root.as_path()
            || lib.is_preview()
            || !lib.is_writable()
            || settings["assistantEnabled"] != true
            || Model::from_settings(settings, true).is_err()
            || self
                .entries
                .iter()
                .any(|entry| !creation_enabled(settings, creation_kind(entry)))
        {
            return Err(lang.error(
                "Библиотека или настройки создания изменились.",
                "The library or creation settings changed.",
            ));
        }
        let mut existing = Vec::new();
        for entry in &self.entries {
            if let Some(stored) = lib.get(&entry.id) {
                if stored != entry {
                    return Err(resona_library::Error::Changed.into());
                }
                existing.push(created_item(stored, false));
            }
        }
        if !existing.is_empty() {
            return if existing.len() == self.entries.len() {
                Ok(existing)
            } else {
                Err(resona_library::Error::Changed.into())
            };
        }
        let requested: HashSet<_> = self
            .entries
            .iter()
            .filter(|entry| !entry.objects.is_empty())
            .map(creation_key)
            .collect();
        let objects = lib.entries();
        if objects.into_iter().flat_map(|e| &e.objects).any(|topic| {
            let kind = type_key(topic);
            std::iter::once(string(&topic["title"]))
                .chain(list(&topic["aliases"]).iter().filter_map(Value::as_str))
                .any(|title| requested.contains(&(kind.clone(), normalize_topic_text(title))))
        }) {
            return Err(lang.error(
                "Один из объектов уже есть в библиотеке. Ничего не создано.",
                "An item already exists in your library. Nothing was created.",
            ));
        }
        lib.put_new_entries(self.entries.clone())?;
        Ok(self
            .entries
            .iter()
            .map(|entry| created_item(entry, true))
            .collect())
    }
}

pub fn confirm_proposal(lib: &mut Library, topic: &Value) -> Result<String> {
    confirm_with_related(lib, topic, &[])
}

pub fn confirm_with_related(lib: &mut Library, topic: &Value, drafts: &[Value]) -> Result<String> {
    let p = lib.settings();
    let l = Locale::from_settings(p);
    if p["assistantEnabled"] != true
        || Model::from_settings(p, true).is_err()
        || p["objectMode"] == "off"
        || !Visibility::from_settings(p).allows(string(&topic["type"]))
    {
        return Err(l.error(
            "Создание объектов отключено.",
            "Object creation is disabled.",
        ));
    }
    let title = string(&topic["title"]);
    if !topic_valid(topic)
        || matches!(string(&topic["type"]), "file" | "link")
        || title.trim().is_empty()
        || len(title) > 240
    {
        return Err(l.error("Проверьте поля объекта.", "Check object fields."));
    }
    let requested = key(topic, title);
    let selected = list(&topic["related"]);
    for o in lib
        .entries()
        .into_iter()
        .flat_map(|e| &e.objects)
        .chain(drafts.iter().filter(|o| selected.contains(&o["id"])))
    {
        if o["id"] == topic["id"]
            || std::iter::once(string(&o["title"]))
                .chain(list(&o["aliases"]).iter().filter_map(Value::as_str))
                .any(|title| key(o, title) == requested)
        {
            return Err(l.error(
                "Этот объект уже есть в библиотеке.",
                "This item already exists in your library.",
            ));
        }
    }
    Ok(lib.create_object_with_related(topic.clone(), drafts)?)
}

pub fn confirm_document(lib: &mut Library, reviewed: &Document) -> Result<String> {
    let p = lib.settings();
    let invalid = || {
        Locale::from_settings(p).error(
            "Проверьте документ и настройки ассистента.",
            "Review the document and assistant settings.",
        )
    };
    if p["assistantEnabled"] != true || Model::from_settings(p, true).is_err() {
        return Err(invalid());
    }
    let doc = document(&serde_json::to_value(reviewed)?).ok_or_else(invalid)?;
    let file = Uuid::new_v4().to_string();
    let mut entry = Entry::new("note", &doc.title);
    entry.extra.insert("source".into(), "".into());
    let id = entry.id.clone();
    lib.put(entry)?;
    let bytes = doc.content.as_bytes();
    let update=lib.add_attachment(&id,&file,bytes,None).and_then(|_|lib.update(&id,json!({
        "status":"ready","objectRecord":true,"objects":[{"id":file,"type":"file","title":doc.title,"at":0,"origin":"manual",
            "file":{"id":file,"name":doc.name,"mime":"text/markdown","size":bytes.len()}}]
    })));
    if let Err(error) = update
        && !lib.get(&id).is_some_and(|e| {
            e.status == "ready" && e.objects.iter().any(|o| o["file"]["id"] == file)
        })
    {
        lib.discard_draft(&id)?;
        return Err(error.into());
    }
    Ok(id)
}
