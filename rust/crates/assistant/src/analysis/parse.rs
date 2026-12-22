use super::Types;
use crate::{len, list, prefix, string};
use regex::Regex;
use resona_library::{Segment, normalize_topic_text, objects::topic_type_key};
use serde_json::{Value, json};
use std::sync::LazyLock;
use uuid::Uuid;

pub fn compact_description(text: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\x60{3}.*?\x60{3}").unwrap());
    static LINKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
    static HEADER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*(?:#{1,6}\s|\|?\s*:?-{3,})").unwrap());
    static LIST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:>\s*|[-*+]\s+(?:\[[ xX]\]\s*)?|[0-9]+\.\s+)").unwrap()
    });
    let plain = LINKS
        .replace_all(&CODE.replace_all(text, " "), "$1")
        .lines()
        .filter(|s| !HEADER.is_match(s))
        .map(|s| LIST.replace(s, ""))
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['*', '_', '\x60', '~', '|'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if len(&plain) <= 280 {
        return plain;
    }
    let cut = prefix(&plain, 279);
    let at = cut
        .rfind(' ')
        .filter(|&i| len(&cut[..i]) > 182)
        .unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end())
}

pub fn analysis_notes(notes: &str, previous: Option<&str>, summary: &str) -> String {
    if summary.is_empty() || notes.contains(summary) {
        return notes.into();
    }
    if notes.trim().is_empty() {
        return summary.into();
    }
    if let Some(previous) = previous.filter(|s| !s.is_empty()) {
        return notes.replacen(previous, summary, 1);
    }
    format!("{notes}\n\n{summary}")
}

fn index(v: &Value) -> Option<usize> {
    v.as_f64()
        .filter(|n| *n >= 0.0 && n.fract() == 0.0)
        .map(|n| n as usize)
}

fn parse_topic(raw: &Value, group: &[Segment], types: &Types, notes: &str) -> Option<Value> {
    let title = raw["title"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let segment = if raw["source"] == "recordingNotes" {
        None
    } else {
        Some(group.get(index(&raw["line"])?)?)
    };
    let text = segment.map_or(notes, |s| s.text.as_str());
    let quote = raw["quote"]
        .as_str()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !(2..=500).contains(&len(&quote))
        || !text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains(&quote)
    {
        return None;
    }
    let kind = raw["type"].as_str()?;
    let mut topic = json!({"id":Uuid::new_v4().to_string(),"type":kind,"title":prefix(title,240),"origin":"analysis"});
    if kind == "custom" {
        let key = normalize_topic_text(raw["customType"].as_str()?);
        topic["customType"] = types
            .custom
            .iter()
            .find(|(k, _)| *k == key)?
            .1
            .clone()
            .into();
    } else if !types.builtins.contains(&kind) {
        return None;
    }
    if !types.allowed.contains(&topic_type_key(&topic)) {
        return None;
    }
    let desc = string(&raw["description"]).trim();
    if !desc.is_empty() {
        topic["description"] = prefix(desc, 3000).into()
    }
    if kind == "task" {
        let name = string(&raw["assignee"]);
        if len(name) <= 120 && !name.trim().is_empty() && quote.contains(name.trim()) {
            topic["assignee"] = name.trim().into()
        }
        if raw["priority"] == "raised" {
            topic["priority"] = "raised".into()
        }
    }
    if let Some(s) = segment {
        topic["channel"] = s.channel.as_str().into();
        topic["at"] = s.start.into();
        topic["evidence"] = json!([{"channel":s.channel,"at":s.start,"quote":quote}]);
    } else {
        topic["at"] = 0.into();
        topic["noteQuote"] = quote.into();
    }
    Some(topic)
}

pub(super) fn candidates(
    raw: &[Value],
    group: &[Segment],
    types: &Types,
    notes: &str,
) -> Vec<Value> {
    let mut batch = raw
        .iter()
        .map(|o| parse_topic(o, group, types, notes))
        .collect::<Vec<_>>();
    if types.objects() {
        for (i, obj) in raw.iter().enumerate() {
            if batch[i].is_none() {
                continue;
            }
            let mut links = vec![];
            for id in list(&obj["related"])
                .iter()
                .filter_map(index)
                .filter(|&j| j != i)
                .filter_map(|j| batch.get(j)?.as_ref())
                .map(|o| &o["id"])
            {
                if !links.contains(id) {
                    links.push(id.clone())
                }
                if links.len() >= 64 {
                    break;
                }
            }
            if !links.is_empty() {
                batch[i].as_mut().unwrap()["related"] = links.into()
            }
        }
    }
    batch.into_iter().flatten().collect()
}
