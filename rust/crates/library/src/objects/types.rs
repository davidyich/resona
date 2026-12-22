use super::{extra, list, normalized, string, topic_type_key};
use crate::{Entry, Error, Library, Result, entry::now};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;

pub const TYPES: [&str; 7] = ["person", "project", "term", "fact", "task", "file", "link"];
pub const COLORS: [&str; 10] = [
    "accent", "gray", "red", "orange", "amber", "green", "teal", "blue", "purple", "pink",
];
pub fn default_icon(key: &str) -> &'static str {
    match key {
        "person" => "User",
        "project" => "Folder",
        "term" => "Tag",
        "fact" => "Quote",
        "task" => "ListTodo",
        "file" => "FileText",
        "link" => "Link2",
        _ => "Shapes",
    }
}
pub fn type_label(key: &str, ru: bool, plural: bool) -> &'static str {
    let labels = match key {
        "person" => ["Человек", "Люди", "Person", "People"],
        "project" => ["Проект", "Проекты", "Project", "Projects"],
        "term" => ["Термин", "Термины", "Term", "Terms"],
        "fact" => ["Факт", "Факты", "Fact", "Facts"],
        "task" => ["Задача", "Задачи", "Task", "Tasks"],
        "file" => ["Файл", "Файлы", "File", "Files"],
        "link" => ["Веб-ссылка", "Веб-ссылки", "Web link", "Web links"],
        _ => ["Свой тип", "Свой тип", "Custom type", "Custom type"],
    };
    labels[usize::from(!ru) * 2 + usize::from(plural)]
}
pub fn can_reclassify(key: &str) -> bool {
    matches!(key, "person" | "project" | "term" | "fact") || key.starts_with("custom:")
}
fn custom_key(name: &str) -> String {
    format!("custom:{}", normalized(name))
}
fn valid_style(v: &Value) -> bool {
    let icon = string(&v["icon"]);
    let key = string(&v["key"]);
    v.get("description")
        .is_none_or(|d| d.as_str().is_some_and(|s| s.encode_utf16().count() <= 500))
        && icon.len() <= 64
        && icon.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && icon.bytes().all(|b| b.is_ascii_alphanumeric())
        && COLORS.contains(&string(&v["color"]))
        && match v.get("name") {
            Some(value) => value.as_str().is_some_and(|name| {
                !name.trim_matches(crate::topic::js_space).is_empty()
                    && name.encode_utf16().count() <= 60
                    && key == custom_key(name)
            }),
            None => TYPES.contains(&key),
        }
}
pub fn valid_topic_styles(styles: &Value) -> bool {
    let mut keys = HashSet::new();
    styles.as_array().is_some_and(|styles| {
        styles
            .iter()
            .all(|style| valid_style(style) && keys.insert(string(&style["key"])))
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogType {
    pub key: String,
    pub label: String,
    pub count: usize,
    pub pending: usize,
}
pub fn type_catalog(lib: &Library) -> Vec<CatalogType> {
    let p = lib.settings();
    let ru = p["uiLanguage"] == "ru";
    let mut types = IndexMap::<String, CatalogType>::new();
    let mut add = |key: String, label: &str, pending: bool, count: bool| {
        let item = types.entry(key.clone()).or_insert_with(|| CatalogType {
            key,
            label: label.into(),
            count: 0,
            pending: 0,
        });
        item.count += usize::from(count);
        item.pending += usize::from(pending);
    };
    for key in TYPES {
        add(key.into(), type_label(key, ru, true), false, false)
    }
    for style in list(&p["topicStyles"]) {
        if let Some(name) = style["name"].as_str() {
            add(string(&style["key"]).into(), name, false, false)
        }
    }
    for e in lib.entries() {
        for (topics, pending) in [
            (e.objects.as_slice(), false),
            (list(extra(e, "suggestions")), true),
        ] {
            for o in topics {
                let label = o["customType"]
                    .as_str()
                    .unwrap_or_else(|| type_label(string(&o["type"]), ru, true));
                add(topic_type_key(o), label, pending, !pending)
            }
        }
    }
    types
        .into_values()
        .filter(|t| t.key != "fact" || t.count + t.pending > 0)
        .collect()
}

pub struct TypePlan {
    pub styles: Vec<Value>,
    pub changes: Vec<Entry>,
    pub deletions: Vec<(String, Value)>,
    settings: Value,
}
fn remap(values: &mut Vec<Value>, source: &str, to: Option<&str>) {
    let mut seen = HashSet::new();
    values.retain_mut(|v| {
        if *v == source {
            let Some(to) = to else { return false };
            *v = to.into();
        }
        seen.insert(v.clone())
    })
}

pub fn plan_type_change(lib: &Library, change: &Value) -> Result<TypePlan> {
    let p = lib.settings();
    let types = type_catalog(lib);
    let kind = string(&change["kind"]);
    let source = string(&change["source"]);
    let item = types.iter().find(|t| t.key == source);
    if item.is_none() && (change.get("source").is_some() || kind != "save") {
        return Err(Error::InvalidEntry);
    }
    let mut styles = list(&p["topicStyles"]).to_vec();
    let mut changes = vec![];
    let mut deletions = vec![];
    let mut destination = None;
    let mut replacement = None;
    match kind {
        "save" => {
            let custom = item.is_none() || source.starts_with("custom:");
            let name = string(&change["name"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let current = styles.iter().position(|style| style["key"] == source);
            let description = change
                .get("description")
                .or_else(|| current.and_then(|i| styles[i].get("description")));
            if description.is_some_and(|v| !v.is_string()) {
                return Err(Error::InvalidEntry);
            }
            let description = description.map(string).unwrap_or("").trim();
            let mut style = json!({"icon":change["icon"],"color":change["color"]});
            if !description.is_empty() {
                style["description"] = description.into()
            }
            if custom {
                let canon = normalized(&name);
                if canon.is_empty() || description.is_empty() {
                    return Err(Error::InvalidEntry);
                }
                let collision = types.iter().any(|t| {
                    t.key != source
                        && (normalized(&t.label) == canon
                            || (!t.key.starts_with("custom:")
                                && normalized(type_label(&t.key, p["uiLanguage"] == "ru", false))
                                    == canon))
                });
                if collision && item.is_none_or(|t| t.label != name) {
                    return Err(Error::InvalidEntry);
                }
                let key = custom_key(&name);
                style["key"] = key.clone().into();
                style["name"] = name.clone().into();
                if item.is_some_and(|t| t.label != name) {
                    destination = Some(("custom", Some(name)))
                }
                replacement = Some(key);
            } else {
                style["key"] = source.into()
            }
            if !valid_style(&style) {
                return Err(Error::InvalidEntry);
            }
            if let Some(i) = current {
                styles[i] = style
            } else {
                styles.push(style)
            }
        }
        "merge" => {
            let target = types
                .iter()
                .find(|t| t.key == change["target"])
                .ok_or(Error::InvalidEntry)?;
            if target.key == source || !can_reclassify(source) || !can_reclassify(&target.key) {
                return Err(Error::InvalidEntry);
            }
            replacement = Some(target.key.clone());
            destination = Some(if target.key.starts_with("custom:") {
                ("custom", Some(target.label.clone()))
            } else {
                (target.key.as_str(), None)
            });
            if source.starts_with("custom:") {
                styles.retain(|v| v["key"] != source)
            }
        }
        "remove" if source.starts_with("custom:") => {
            if item.is_some_and(|t| t.count + t.pending > 0) {
                if change["deleteObjects"] != true {
                    return Err(Error::InvalidEntry);
                }
                super::relations::plan_type_removal(lib, source, &mut changes, &mut deletions)?;
            }
            styles.retain(|v| v["key"] != source);
        }
        _ => return Err(Error::InvalidEntry),
    }
    if let Some((kind, label)) = destination {
        for before in lib.entries() {
            if !before
                .objects
                .iter()
                .chain(list(extra(before, "suggestions")))
                .any(|o| topic_type_key(o) == source)
            {
                continue;
            }
            let mut after = before.clone();
            after.updated_at = now().max(before.updated_at + 1);
            let suggestions = after
                .extra
                .get_mut("suggestions")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten();
            for object in after
                .objects
                .iter_mut()
                .chain(suggestions)
                .filter(|o| topic_type_key(o) == source)
            {
                object["type"] = kind.into();
                if let Some(label) = &label {
                    object["customType"] = label.as_str().into()
                } else {
                    object
                        .as_object_mut()
                        .ok_or(Error::InvalidEntry)?
                        .remove("customType");
                }
            }
            after.validate()?;
            changes.push(after);
        }
    }
    let mut excluded = list(&p["excludedAnalysisTypes"]).to_vec();
    if source.starts_with("custom:") && excluded.iter().any(|key| key == source) {
        remap(
            &mut excluded,
            source,
            if kind == "save" {
                replacement.as_deref()
            } else {
                None
            },
        )
    }
    let mut recipes = list(&p["recipes"]).to_vec();
    if !source.is_empty() && (replacement.is_some() || kind == "remove") {
        for recipe in &mut recipes {
            let Some(keys) = recipe["types"].as_array_mut() else {
                continue;
            };
            if !keys.iter().any(|k| k == source) {
                continue;
            }
            if kind == "remove" && keys.iter().all(|k| k == source) {
                recipe["repeat"] = "manual".into()
            } else {
                remap(keys, source, replacement.as_deref())
            }
        }
    }
    let settings = json!({"topicStyles":styles,"excludedAnalysisTypes":excluded,"recipes":recipes});
    Ok(TypePlan {
        styles,
        changes,
        deletions,
        settings,
    })
}

impl Library {
    /// Validate every affected recording and suggestion before updating any
    /// file. Publish the new in-memory index only once the settings commit.
    pub fn change_topic_type(
        &mut self,
        change: &Value,
        revision: u64,
        analyzing: &HashSet<String>,
    ) -> Result<()> {
        let plan = plan_type_change(self, change)?;
        if (!plan.changes.is_empty() || !plan.deletions.is_empty() || change["kind"] == "remove")
            && self.revision() != revision
        {
            return Err(Error::Changed);
        }
        if plan.changes.iter().any(|e| {
            analyzing.contains(&e.id)
                || matches!(e.status.as_str(), "recording" | "importing" | "processing")
        }) {
            return Err(Error::Changed);
        }
        for (id, _) in &plan.deletions {
            if analyzing.contains(id) {
                return Err(Error::Changed);
            }
        }
        self.update_settings_and_records(plan.settings, plan.changes, plan.deletions)
    }
}
