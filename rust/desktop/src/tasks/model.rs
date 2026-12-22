use crate::style::Language;
use resona_library::{Entry, Library, topic_valid};
use serde_json::{Value, json};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug)]
pub(super) struct TaskId {
    pub entry: String,
    pub topic: String,
    pub revision: i64,
}

pub(super) struct Task<'a> {
    pub entry: &'a Entry,
    pub topic: &'a Value,
    pub status: usize,
}

impl Task<'_> {
    pub fn id(&self) -> TaskId {
        TaskId {
            entry: self.entry.id.clone(),
            topic: string(self.topic, "id").to_owned(),
            revision: self.entry.updated_at,
        }
    }
}

pub(super) fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub(super) fn strings<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

#[derive(Debug)]
pub(super) struct Status {
    pub id: String,
    pub label: String,
}

impl Status {
    fn new(id: &str, label: &str) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
        }
    }
}

pub(super) fn statuses(prefs: &Value, lang: Language) -> Vec<Status> {
    let mut list = vec![
        Status::new("todo", lang.t("К выполнению", "To do")),
        Status::new("active", lang.t("В работе", "In progress")),
    ];
    if let Some(custom) = prefs["taskStatuses"].as_array() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let valid = custom.len() <= 32
            && custom.iter().all(|item| {
                let id = string(item, "id");
                let name = string(item, "name");
                !matches!(id, "" | "todo" | "active" | "done")
                    && !name.trim().is_empty()
                    && id.encode_utf16().count() <= 128
                    && name.encode_utf16().count() <= 128
                    && ids.insert(id)
                    && names.insert(name.trim().nfkc().collect::<String>().to_lowercase())
            });
        if valid {
            list.extend(
                custom
                    .iter()
                    .map(|item| Status::new(string(item, "id"), string(item, "name"))),
            );
        }
    }
    list.push(Status::new("done", lang.t("Готово", "Done")));
    list
}

pub(super) fn status(topic: &Value, list: &[Status]) -> usize {
    if topic["done"] == true {
        return list.len() - 1;
    }
    list.iter()
        .position(|s| topic["status"] == s.id)
        .unwrap_or(usize::from(topic["inProgress"] == true))
}

pub(super) fn apply_status(topic: &mut Value, id: &str) {
    topic["status"] = json!(id);
    topic["done"] = json!(id == "done");
    if matches!(id, "todo" | "done") {
        if let Some(map) = topic.as_object_mut() {
            map.remove("inProgress");
        }
    } else {
        topic["inProgress"] = Value::Bool(true);
    }
    topic["origin"] = json!("manual");
}

pub(super) fn locked(entry: &Entry) -> bool {
    matches!(
        entry.status.as_str(),
        "recording" | "processing" | "importing"
    )
}

pub(super) fn tasks<'a>(library: &'a Library, list: &[Status]) -> Vec<Task<'a>> {
    if library.settings()["showTasks"] == false {
        return vec![];
    }
    let mut result = Vec::new();
    for entry in library.entries() {
        if entry.extra.get("deleted") == Some(&Value::Bool(true)) {
            continue;
        }
        for topic in &entry.objects {
            if topic["type"] == "task" {
                result.push(Task {
                    entry,
                    topic,
                    status: status(topic, list),
                });
            }
        }
    }
    let rank = |task: &Task<'_>| match string(task.topic, "priority") {
        "high" => 0,
        "raised" => 1,
        "low" => 3,
        _ => 2,
    };
    let start = |task: &Task<'_>| task.topic["scheduledAt"].as_i64().unwrap_or(i64::MAX);
    let when =
        |task: &Task<'_>| task.entry.created_at as f64 + task.topic["at"].as_f64().unwrap_or(0.);
    result.sort_by(|a, b| {
        start(a)
            .cmp(&start(b))
            .then_with(|| rank(a).cmp(&rank(b)))
            .then_with(|| when(b).total_cmp(&when(a)))
    });
    result
}

pub(super) fn tags(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    text.split([',', '\n'])
        .filter_map(|raw| {
            let normalized = raw.nfkc().collect::<String>();
            let tag = normalized
                .trim_start_matches(|c: char| c == '#' || c.is_whitespace())
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (!tag.is_empty() && seen.insert(tag.to_lowercase())).then_some(tag)
        })
        .collect()
}

pub(super) fn lookup<'a>(
    library: &'a Library,
    id: &TaskId,
    l: Language,
) -> Result<(&'a Entry, usize), String> {
    let changed = l.t(
        "Задача изменилась. Откройте её заново.",
        "Task changed. Reopen it.",
    );
    let entry = library.get(&id.entry).ok_or(changed)?;
    if entry.updated_at != id.revision {
        return Err(changed.into());
    }
    if locked(entry) {
        return Err(l
            .t(
                "Запись ещё обрабатывается.",
                "This recording is still being processed.",
            )
            .into());
    }
    let index = entry
        .objects
        .iter()
        .position(|o| o["id"] == id.topic && o["type"] == "task")
        .ok_or(changed)?;
    Ok((entry, index))
}

// Keep the occurrence tied to its source. Removing a recording's task must
// never delete the recording or detach any of its other objects.
#[cfg(test)]
pub(super) fn save(
    library: &mut Library,
    id: Option<&TaskId>,
    task: Option<Value>,
    l: Language,
) -> Result<(), String> {
    save_checked(library, id, task, l, &[], &HashSet::new())
}

pub(super) fn save_checked(
    library: &mut Library,
    id: Option<&TaskId>,
    task: Option<Value>,
    l: Language,
    pairs: &[resona_library::objects::UnlinkRelation],
    analyzing: &HashSet<String>,
) -> Result<(), String> {
    save_checked_with_related(library, id, task, l, pairs, analyzing, &[])
}

pub(super) fn save_checked_with_related(
    library: &mut Library,
    id: Option<&TaskId>,
    task: Option<Value>,
    l: Language,
    pairs: &[resona_library::objects::UnlinkRelation],
    analyzing: &HashSet<String>,
    drafts: &[Value],
) -> Result<(), String> {
    if library.settings()["showTasks"] == false {
        return Err(l.t("Задачи отключены.", "Tasks are disabled.").into());
    }
    let invalid = l.t("Проверьте поля задачи.", "Check the task fields.");
    if let Some(value) = &task
        && (!topic_valid(value)
            || value["type"] != "task"
            || string(value, "title").trim().is_empty())
    {
        return Err(invalid.into());
    }
    let Some(id) = id else {
        return library
            .create_object_with_related(task.ok_or(invalid)?, drafts)
            .map(|_| ())
            .map_err(|error| error.to_string());
    };
    lookup(library, id, l)?;
    if let Some(task) = task {
        if task["id"] != id.topic {
            return Err(invalid.into());
        }
        library.save_object_with_related(&id.entry, id.revision, task, pairs, analyzing, drafts)
    } else {
        library.remove_object_checked(&id.entry, id.revision, &id.topic, analyzing)
    }
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str) -> Value {
        json!({"title":title,"type":"task","id":uuid::Uuid::new_v4().to_string(),"at":0,"origin":"manual"})
    }

    #[test]
    fn cycle_and_fallback_for_removed_stages() {
        let list = statuses(
            &json!({"taskStatuses":[{"id":"approval","name":"Approval"},{"id":"monitor","name":"Monitoring"}]}),
            Language::En,
        );
        let mut topic = task("Review");
        for expected in ["active", "approval", "monitor", "done", "todo"] {
            let next = &list[(status(&topic, &list) + 1) % list.len()].id;
            apply_status(&mut topic, next);
            assert_eq!(list[status(&topic, &list)].id, expected);
            assert_eq!(topic["done"], expected == "done");
            assert_eq!(
                topic.get("inProgress").is_some(),
                !matches!(expected, "done" | "todo")
            );
        }
        apply_status(&mut topic, "monitor");
        let remaining = statuses(&json!({}), Language::En);
        assert_eq!(remaining[status(&topic, &remaining)].id, "active");
        for invalid in [
            json!([{"id":"todo","name":"Review"}]),
            json!([{"id":"a","name":"Review"},{"id":"b","name":" review "}]),
        ] {
            assert_eq!(
                statuses(&json!({"taskStatuses":invalid}), Language::Ru).len(),
                3
            );
        }
    }

    #[test]
    fn independent_untitled_tasks_and_recording_edits_preserve_siblings() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut library = Library::open_writable(dir.path())?;
        let lang = Language::En;
        let list = statuses(&json!({}), lang);
        for _ in 0..2 {
            let mut item = task("New task");
            item["tags"] = json!(tags(" #plan,＃Plan, Мой   проект, #цель"));
            assert_eq!(item["tags"], json!(["plan", "Мой проект", "цель"]));
            save(&mut library, None, Some(item), lang).unwrap();
        }
        let mut meeting = Entry::new("meeting", "Morning");
        meeting.status = "ready".into();
        let mut first = task("Discuss");
        first["scheduledAt"] = json!(1730000000000i64);
        first["channel"] = json!("mic");
        let second = task("Next");
        meeting.objects = vec![first.clone(), second.clone()];
        let id = meeting.id.clone();
        library.put(meeting)?;
        let initial = tasks(&library, &list);
        assert_eq!(initial.len(), 4);
        let selected = initial[0].id();
        assert_eq!(selected.entry, id);
        apply_status(&mut first, "done");
        save(&mut library, Some(&selected), Some(first.clone()), lang).unwrap();
        assert!(save(&mut library, Some(&selected), None, lang).is_err());
        drop(library);
        let mut library = Library::open_writable(dir.path())?;
        let current = tasks(&library, &list);
        assert_eq!(current[0].topic, &first);
        let selected = current[0].id();
        let separate = current.iter().find(|t| t.entry.id != id).unwrap().id();
        save(&mut library, Some(&selected), None, lang).unwrap();
        assert_eq!(library.get(&id).unwrap().objects, [second]);
        save(&mut library, Some(&separate), None, lang).unwrap();
        assert!(library.get(&separate.entry).is_none());
        assert_eq!(tasks(&library, &list).len(), 2);
        Ok(())
    }
}
