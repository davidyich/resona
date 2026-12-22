use crate::{Locale, len, list, prefix, string};
use regex::Regex;
use resona_library::{Entry, normalize_topic_text};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
use url::Url;
use uuid::Uuid;

pub(crate) fn visible(e: &Entry) -> bool {
    e.kind != "dictation" && e.extra.get("deleted") != Some(&Value::Bool(true))
}

pub(crate) fn tasks(e: &Entry) -> impl Iterator<Item = &Value> {
    e.objects
        .iter()
        .chain(e.extra.get("suggestions").map(list).unwrap_or_default())
        .filter(|o| o["type"] == "task")
}
pub(crate) fn summary_tasks(
    candidates: &[Value],
    notes: &str,
    entries: &[&Entry],
    settings: &Value,
) -> Vec<Value> {
    if settings["showTasks"] == false
        || settings["objectMode"] == "off"
        || list(&settings["excludedAnalysisTypes"])
            .iter()
            .any(|k| k == "task")
    {
        return vec![];
    }
    let mut known = HashSet::new();
    for e in entries.iter().filter(|e| visible(e)) {
        for task in tasks(e) {
            known.insert(normalize_topic_text(string(&task["title"])));
            known.extend(
                list(&task["aliases"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(normalize_topic_text),
            );
        }
    }
    let mut result = vec![];
    for task in candidates.iter().take(100) {
        let quote = string(&task["quote"]).trim();
        let title = prefix(string(&task["title"]).trim(), 240);
        if title.is_empty()
            || len(quote) < 2
            || !notes.contains(quote)
            || !known.insert(normalize_topic_text(&title))
        {
            continue;
        }
        let mut item = json!({"id":Uuid::new_v4().to_string(),"type":"task","at":0,"origin":"analysis","title":title,"noteQuote":prefix(quote,500)});
        if let Some(description) = task["description"].as_str() {
            item["description"] = prefix(description, 3000).into()
        }
        if let Some(assignee) = task["assignee"].as_str()
            && quote.contains(assignee)
        {
            item["assignee"] = prefix(assignee, 120).into()
        }
        result.push(item)
    }
    result
}

fn valid_link(value: &str) -> Option<Url> {
    if len(value) > 4096
        || value
            .chars()
            .any(|c| c.is_whitespace() || c < ' ' || c == '\\')
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}
pub fn web_links(text: &str) -> Vec<String> {
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)(?-u:\b)https?://[^\s<>"'«»“”]+"#).unwrap());
    let mut seen = HashSet::new();
    let mut links = vec![];
    for m in LINK.find_iter(text) {
        let mut s = m
            .as_str()
            .trim_end_matches(['.', ',', '!', '?', ';', ':', '…']);
        for (left, right) in [('(', ')'), ('[', ']'), ('{', '}')] {
            for _ in 0..s
                .matches(right)
                .count()
                .saturating_sub(s.matches(left).count())
            {
                if let Some(next) = s.strip_suffix(right) {
                    s = next
                } else {
                    break;
                }
            }
        }
        if let Some(url) = valid_link(s)
            && seen.insert(url)
        {
            links.push(s.to_string())
        }
    }
    links
}

pub fn summary_materials(sources: &[&Entry], all: &[&Entry], l: Locale) -> String {
    let catalog: HashMap<_, _> = all
        .iter()
        .filter(|e| visible(e))
        .flat_map(|e| &e.objects)
        .map(|o| (string(&o["id"]), o))
        .collect();
    let mut ids = HashSet::new();
    let mut urls = HashSet::new();
    let mut links = vec![];
    let sources = sources.iter().copied().filter(|e| visible(e));
    for e in sources.clone() {
        let linked = e
            .extra
            .get("objectLinks")
            .map(list)
            .unwrap_or_default()
            .iter()
            .filter_map(|r| catalog.get(string(&r["topicId"])).copied());
        for o in e.objects.iter().chain(linked) {
            let id = string(&o["id"]);
            if !matches!(string(&o["type"]), "file" | "link") || !ids.insert(id) {
                continue;
            }
            if let Some(url) = valid_link(string(&o["url"]))
                && !urls.insert(url)
            {
                continue;
            }
            let title = string(&o["title"]).replace(['[', ']', '\\'], " ");
            links.push(format!("- [{title}](#resona-object-{id})"));
        }
    }
    for e in sources {
        let body = [e.notes.as_str(), e.recording_notes.as_deref().unwrap_or("")]
            .into_iter()
            .chain(e.segments.iter().map(|s| s.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        for raw in web_links(&body) {
            if let Some(url) = valid_link(&raw)
                && urls.insert(url.clone())
            {
                links.push(format!("- [{}](<{raw}>)", url.host_str().unwrap_or("")));
            }
        }
    }
    if links.is_empty() {
        String::new()
    } else {
        format!(
            "\n\n## {}\n\n{}",
            l.t(
                "Файлы и ссылки за период",
                "Files and links from this period"
            ),
            links.join("\n")
        )
    }
}
