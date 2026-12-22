//! Recording analysis splits at utterance boundaries. The selected model, notes,
//! prompts and source revision are fixed for the job. Visibility is rechecked
//! before each call and once more when matching suggestions to the live catalog.
mod parse;
mod prompts;

use crate::{
    Error, Locale, Model, Provider, Result, chat::analysis_instructions, len, list, prefix, string,
    unfence, web_links,
};
pub use parse::{analysis_notes, compact_description};
use resona_library::{
    Entry, Library, Segment, normalize_topic_text,
    objects::{NameIndex, apply_suggestions, new_suggestions, topic_key},
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub struct AnalysisPolicy {
    objects: bool,
    tasks: bool,
    excluded: HashSet<String>,
}
impl AnalysisPolicy {
    pub fn from_settings(p: &Value) -> Self {
        let enabled = p["objectMode"] != "off";
        Self {
            objects: enabled && p["showObjects"] == true,
            tasks: enabled && p["showTasks"] != false,
            excluded: list(&p["excludedAnalysisTypes"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        }
    }
}
struct Types {
    allowed: HashSet<String>,
    builtins: Vec<&'static str>,
    custom: Vec<(String, String)>,
}
impl Types {
    fn intersect(initial: &AnalysisPolicy, current: &AnalysisPolicy, labels: &[String]) -> Self {
        let objects = initial.objects && current.objects;
        let enabled =
            |key: &str| !initial.excluded.contains(key) && !current.excluded.contains(key);
        let builtins = ["person", "project", "term", "task"]
            .into_iter()
            .filter(|&t| {
                enabled(t)
                    && if t == "task" {
                        initial.tasks && current.tasks
                    } else {
                        objects
                    }
            })
            .collect::<Vec<_>>();
        let mut allowed = builtins
            .iter()
            .map(|t| t.to_string())
            .collect::<HashSet<_>>();
        let mut custom = vec![];
        if objects {
            for label in labels {
                if label.trim().is_empty() || len(label) > 60 {
                    continue;
                }
                let name = normalize_topic_text(label);
                let key = format!("custom:{name}");
                if enabled(&key) && allowed.insert(key) {
                    custom.push((name, label.clone()))
                }
                if custom.len() == 100 {
                    break;
                }
            }
        }
        Self {
            allowed,
            builtins,
            custom,
        }
    }
    fn objects(&self) -> bool {
        self.allowed.iter().any(|k| k != "task")
    }
    fn tasks(&self) -> bool {
        self.allowed.contains("task")
    }
}

pub struct Analysis {
    id: String,
    revision: i64,
    model: Model,
    initial: AnalysisPolicy,
    automatic: bool,
    instructions: String,
    context: Value,
    created: String,
    recording_notes: String,
    segments: Vec<Segment>,
    ask_title: bool,
    labels: Vec<String>,
    styles: Vec<Value>,
    names: NameIndex,
    cursor: usize,
    candidates: Vec<Value>,
    summaries: Vec<String>,
    title: Option<String>,
    description: String,
    complete: bool,
}

impl Analysis {
    pub fn prepare(lib: &Library, id: &str) -> Result<Self> {
        let p = lib.settings();
        let l = Locale::from_settings(p);
        let e = lib.get(id).ok_or(resona_library::Error::NotFound)?;
        if e.kind == "dictation"
            || e.segments.is_empty()
            || matches!(e.status.as_str(), "recording" | "processing" | "importing")
        {
            return Err(l.error(
                "Сначала расшифруйте запись",
                "Transcribe the recording first",
            ));
        }
        let model = Model::from_settings(p, false).map_err(|_| {
            l.error(
                "Выберите модель и укажите ключ в разделе «Анализ»",
                "Choose a model and enter the key in Analysis",
            )
        })?;
        let initial = AnalysisPolicy::from_settings(p);
        let recording_notes = e.recording_notes.clone().unwrap_or_default();
        let mut context =
            json!({"recordingNotes":recording_notes,"markedUrls":web_links(&recording_notes)});
        let title_source = e.extra.get("titleSource").and_then(Value::as_str);
        if title_source == Some("manual") {
            context["userTitle"] = e.title.as_str().into()
        }
        let mut labels = vec![];
        let styles = list(&p["topicStyles"]).to_vec();
        let mut names = NameIndex::default();
        if initial.objects || initial.tasks {
            let entries = lib.entries();
            if initial.objects {
                let mut seen = HashSet::new();
                for label in styles.iter().filter_map(|s| s["name"].as_str()).chain(
                    entries
                        .iter()
                        .flat_map(|e| &e.objects)
                        .filter_map(|o| o["customType"].as_str()),
                ) {
                    if seen.insert(normalize_topic_text(label)) {
                        labels.push(label.to_owned())
                    }
                }
            }
            names = NameIndex::new(&entries);
        }
        Ok(Self {
            id: e.id.clone(),
            revision: e.updated_at,
            model,
            initial,
            automatic: p["objectMode"] == "automatic",
            instructions: analysis_instructions(p),
            context,
            created: format!("{:.3}", jiff::Timestamp::from_millisecond(e.created_at)?),
            recording_notes,
            segments: e.segments.clone(),
            ask_title: title_source == Some("default"),
            labels,
            styles,
            names,
            cursor: 0,
            candidates: vec![],
            summaries: vec![],
            title: None,
            description: String::new(),
            complete: false,
        })
    }

    /// Perform one provider request. A true result is ready to commit.
    pub fn advance(&mut self, provider: &impl Provider, current: &AnalysisPolicy) -> Result<bool> {
        if self.complete {
            return Ok(true);
        }
        if self.cursor == self.segments.len() {
            self.combine(provider)?;
            self.complete = true;
            return Ok(true);
        }
        let mut count = 0;
        let mut end = self.cursor;
        for s in &self.segments[self.cursor..] {
            let size = len(&s.text);
            if end > self.cursor && count + size > 24_000 {
                break;
            }
            count += size + 60;
            end += 1;
        }
        let group = &self.segments[self.cursor..end];
        let types = Types::intersect(&self.initial, current, &self.labels);
        let descriptions = self
            .styles
            .iter()
            .filter_map(|style| {
                let key = string(&style["key"]);
                if !types.allowed.contains(key) || string(&style["description"]).trim().is_empty() {
                    return None;
                }
                Some(if let Some(name) = style["name"].as_str() {
                    json!({"type":"custom","customType":name,"description":style["description"]})
                } else {
                    json!({"type":key,"description":style["description"]})
                })
            })
            .collect::<Vec<_>>();
        let mut content = self.context.clone();
        content["recordedAt"] = self.created.as_str().into();
        if !types.allowed.is_empty() {
            let matches = self
                .names
                .names(group, Some(&types.allowed), &self.recording_notes);
            if types.objects() {
                content["existingObjects"] = matches.into();
                content["customTypes"] =
                    types.custom.iter().map(|(_, label)| json!(label)).collect();
            } else {
                content["existingTasks"] =
                    matches.into_iter().map(|mut o| o["title"].take()).collect();
            }
        }
        let title = self.ask_title && self.title.is_none();
        let system = self.prompt(&types, !descriptions.is_empty(), title);
        if !descriptions.is_empty() {
            content["typeDescriptions"] = descriptions.into()
        }
        content["utterances"] = group
            .iter()
            .enumerate()
            .map(|(line, s)| json!({"line":line,"text":s.text}))
            .collect();
        let answer = self.model.complete(
            provider,
            &system,
            prompts::guidance(self.model.lang),
            &content,
            180,
            true,
        )?;
        let parsed: Value = serde_json::from_str(unfence(&answer))?;
        let summary = parsed["summary"]
            .as_str()
            .filter(|_| types.allowed.is_empty() || parsed["objects"].is_array())
            .ok_or_else(|| {
                self.model.lang.error(
                    "Модель вернула неполный конспект",
                    "The model returned an incomplete summary",
                )
            })?
            .trim();
        if title {
            let name = string(&parsed["title"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !name.is_empty() {
                self.title = Some(prefix(&name, 120))
            }
        }
        if !summary.is_empty() && !self.summaries.iter().any(|s| s == summary) {
            self.summaries.push(summary.into())
        }
        if self.description.is_empty() {
            self.description = compact_description(string(&parsed["description"]))
        }
        if !types.allowed.is_empty() {
            self.candidates.extend(parse::candidates(
                list(&parsed["objects"]),
                group,
                &types,
                &self.recording_notes,
            ));
        }
        self.cursor = end;
        self.complete = end == self.segments.len() && self.summaries.len() <= 1;
        Ok(self.complete)
    }

    fn combine(&mut self, provider: &impl Provider) -> Result<()> {
        let mut content = self.context.clone();
        content["summaries"] = json!(self.summaries);
        let system = format!("{}{}", self.instructions, prompts::combine(self.model.lang));
        let answer = self.model.complete(
            provider,
            &system,
            prompts::guidance(self.model.lang),
            &content,
            180,
            true,
        )?;
        self.description.clear();
        let notes = if let Ok(parsed) = serde_json::from_str::<Value>(unfence(&answer))
            && let Some(summary) = parsed["summary"].as_str().filter(|s| !s.trim().is_empty())
        {
            self.description = compact_description(string(&parsed["description"]));
            summary.to_owned()
        } else {
            answer
        };
        self.summaries = vec![notes];
        Ok(())
    }

    pub fn commit(self, lib: &mut Library) -> Result<()> {
        if !self.complete {
            return Err(Error::Cancelled);
        }
        let e = lib.get(&self.id).ok_or(resona_library::Error::NotFound)?;
        if e.updated_at != self.revision {
            return Err(self.model.lang.error(
                "Во время анализа запись изменилась. Запустите анализ ещё раз.",
                "The recording changed during analysis. Analyze it again.",
            ));
        }
        let summary = self.summaries.first().map_or("", String::as_str);
        let notes = analysis_notes(
            &e.notes,
            e.extra.get("analysisSummary").and_then(Value::as_str),
            summary,
        );
        let mut patch = json!({"notes":notes});
        if !summary.is_empty() && notes.contains(summary) {
            patch["analysisSummary"] = summary.into()
        }
        if self.ask_title
            && let Some(title) = self.title
        {
            patch["title"] = title.into();
            patch["titleSource"] = "ai".into();
        }
        if e.extra.get("descriptionSource").and_then(Value::as_str) != Some("manual") {
            let description = compact_description(if self.description.is_empty() {
                summary
            } else {
                &self.description
            });
            if !description.is_empty() {
                patch["description"] = description.into();
                patch["descriptionSource"] = "ai".into()
            }
        }
        if !self.candidates.is_empty() {
            let proposals =
                new_suggestions(&self.candidates, &lib.entries(), lib.settings(), Some(e));
            append_proposals(
                e,
                proposals,
                self.automatic && lib.settings()["objectMode"] == "automatic",
                &mut patch,
            );
        }
        lib.update(&self.id, patch)?;
        Ok(())
    }
}

fn append_proposals(entry: &Entry, mut incoming: Vec<Value>, automatic: bool, patch: &mut Value) {
    let pending = entry.extra.get("suggestions").map_or(&[][..], list);
    let known = pending
        .iter()
        .map(|o| (topic_key(o), string(&o["id"])))
        .collect::<HashMap<_, _>>();
    let linked = pending
        .iter()
        .filter_map(|o| Some((o["existingId"].as_str()?, string(&o["id"]))))
        .collect::<HashMap<_, _>>();
    let aliases = incoming
        .iter()
        .filter_map(|o| {
            let old = linked
                .get(string(&o["existingId"]))
                .or_else(|| known.get(&topic_key(o)))?;
            Some((string(&o["id"]).to_owned(), *old))
        })
        .collect::<HashMap<_, _>>();
    incoming.retain(|o| !aliases.contains_key(string(&o["id"])));
    if incoming.is_empty() {
        return;
    }
    for topic in &mut incoming {
        if let Some(related) = topic.get_mut("related").and_then(Value::as_array_mut) {
            for id in related {
                if let Some(old) = aliases.get(string(id)) {
                    *id = (*old).into()
                }
            }
        }
    }
    let proposals = Value::Array(pending.iter().chain(&incoming).cloned().collect());
    if !automatic {
        patch["suggestions"] = proposals;
        return;
    }
    let mut source = entry.clone();
    source.extra.insert("suggestions".into(), proposals);
    let reviewed = apply_suggestions(&source, &incoming, pending);
    patch["objects"] = reviewed.objects.into();
    for field in ["objectLinks", "suggestions"] {
        if let Some(items) = reviewed.extra.get(field) {
            patch[field] = items.clone()
        }
    }
}
