//! Explicit, bidirectional allowlist matching desktop/sync-settings.ts.
//! Neither secrets nor device-local flags are part of a remote snapshot.

use crate::{
    objects::valid_topic_styles,
    preferences::{SECTIONS, TINYASR_LANGUAGES, valid_statuses},
    topic::{fold_whitespace, js_space, normalized},
};
use indexmap::IndexSet;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

const BOOL: &[&str] = &[
    "showObjects",
    "meetingsEnabled",
    "voiceNotesEnabled",
    "showTasks",
    "showCalendar",
    "showDictations",
    "showVocabulary",
    "autoTranscribe",
    "silence",
    "separate",
    "pinned",
    "quitToTray",
    "glass",
    "dictationCleanup",
    "autoIndex",
    "assistantEnabled",
    "meetingChosen",
    "dictationChosen",
];
const PROVIDERS: &[&str] = &["openai", "polza", "openrouter", "deepseek"];
const MAPS: &[&str] = &["models", "assistantModels", "effort", "assistantEffort"];
const ANALYSIS: &[&str] = &["person", "project", "term", "task"];
const PERIODS: &[&str] = &["daily", "weekly"];
const FIELDS: &[&str] = &["provider", "model", "prompt", "effort", "time", "weekday"];
const LEVELS: &[&str] = &["auto", "none", "low", "medium", "high"];
const CHOICES: &[(&str, &[&str])] = &[
    ("uiLanguage", &["en", "ru", "es", "pt", "zh"]),
    ("theme", &["light", "dark", "system"]),
    (
        "accent",
        &["green", "blue", "pink", "purple", "orange", "red"],
    ),
    ("calendarView", &["day", "week"]),
    (
        "meeting",
        &[
            "gigaam4",
            "whisperTurbo",
            "whisperSmall",
            "whisper",
            "openai",
        ],
    ),
    (
        "dictation",
        &[
            "parakeet",
            "gigaam4",
            "tinyasr",
            "cohereNano",
            "whisperTurbo",
            "whisperSmall",
        ],
    ),
    ("tinyasrLanguages", TINYASR_LANGUAGES),
    ("cloudModel", &["whisper-1", "gpt-transcribe"]),
    ("provider", PROVIDERS),
    ("assistantProvider", PROVIDERS),
    ("cleanupProvider", PROVIDERS),
    ("objectMode", &["off", "review", "automatic"]),
    ("dictationInsertion", &["instant", "animated"]),
];

fn text(v: &Value, max: usize) -> bool {
    v.as_str().is_some_and(|s| s.encode_utf16().count() <= max)
}
fn choice(v: &Value, choices: &[&str]) -> bool {
    v.as_str().is_some_and(|s| choices.contains(&s))
}
fn time(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        matches!(
            s.as_bytes(),
            [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
                | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
        )
    })
}

fn vocabulary(values: &[Value]) -> Option<Value> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").unwrap());
    let phrase = |v: &Value| {
        text(v, 120)
            && v.as_str().is_some_and(|s| {
                WORD.is_match(s) && !s.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
            })
    };
    let mut keys = HashSet::new();
    if values.len() > 300 {
        return None;
    }
    let mut result = vec![];
    for value in values {
        let aliases = value["aliases"].as_array()?;
        if !phrase(&value["term"])
            || aliases.is_empty()
            || aliases.len() > 20
            || !aliases
                .iter()
                .all(|v| phrase(v) && keys.insert(fold_whitespace(v.as_str().unwrap())))
        {
            return None;
        }
        result.push(json!({"term":value["term"],"aliases":aliases}));
    }
    Some(Value::Array(result))
}

fn statuses(values: &[Value]) -> Option<Value> {
    valid_statuses(values).then(|| {
        Value::Array(
            values
                .iter()
                .map(|v| json!({"id":v["id"],"name":v["name"]}))
                .collect(),
        )
    })
}

pub fn sanitize_settings(input: &Value) -> Value {
    let mut clean = json!({});
    for &k in BOOL {
        if input[k].is_boolean() {
            clean[k] = input[k].clone()
        }
    }
    for &(k, choices) in CHOICES {
        if choice(&input[k], choices) {
            clean[k] = input[k].clone()
        }
    }
    if input["language"]
        .as_str()
        .is_some_and(crate::valid_speech_languages)
    {
        clean["language"] = input["language"].clone();
    }
    if matches!(input["quietMinutes"].as_u64(), Some(0 | 2 | 5 | 10 | 15)) {
        clean["quietMinutes"] = input["quietMinutes"].clone()
    }
    for k in [
        "summaryPrompt",
        "analysisPrompt",
        "cleanupPrompt",
        "cleanupModel",
    ] {
        if text(&input[k], if k == "cleanupModel" { 200 } else { 6000 })
            && (k != "summaryPrompt"
                || !input[k].as_str().unwrap().trim_matches(js_space).is_empty())
        {
            clean[k] = input[k].clone()
        }
    }
    if let Some(order) = input["sectionOrder"].as_array()
        && order.len() == SECTIONS.len()
        && SECTIONS.iter().all(|&s| order.iter().any(|a| a == s))
    {
        clean["sectionOrder"] = input["sectionOrder"].clone();
    }
    for (field, check) in [
        ("taskStatuses", statuses as fn(&[Value]) -> Option<Value>),
        ("vocabulary", vocabulary),
    ] {
        if let Some(value) = input[field].as_array().and_then(|v| check(v)) {
            clean[field] = value
        }
    }
    let styles = &input["topicStyles"];
    if valid_topic_styles(styles) {
        clean["topicStyles"] = styles
            .as_array()
            .unwrap()
            .iter()
            .map(|value| {
                let mut style =
                    json!({"key":value["key"],"icon":value["icon"],"color":value["color"]});
                for key in ["name", "description"] {
                    if value[key].as_str().is_some_and(|s| !s.is_empty()) {
                        style[key] = value[key].clone();
                    }
                }
                style
            })
            .collect();
    }
    if let Some(types) = input["excludedCustomTypes"].as_array() {
        let mut seen = HashSet::new();
        if types.iter().all(|v| {
            v.as_str().is_some_and(|s| {
                seen.insert(s)
                    && (ANALYSIS.contains(&s)
                        || (s
                            .strip_prefix("custom:")
                            .is_some_and(|name| !name.trim_matches(js_space).is_empty())
                            && normalized(s) == s))
            })
        }) {
            clean["excludedCustomTypes"] = types
                .iter()
                .filter(|v| v.as_str().unwrap().starts_with("custom:"))
                .cloned()
                .collect();
        }
    }
    for kind in ANALYSIS {
        let k = format!("extract.{kind}");
        if input[&k].is_boolean() {
            clean[&k] = input[&k].clone()
        }
    }
    for &map in MAPS {
        for provider in PROVIDERS {
            let k = format!("{map}.{provider}");
            let v = &input[&k];
            if if matches!(map, "models" | "assistantModels") {
                text(v, 200)
            } else {
                choice(v, LEVELS)
            } {
                clean[&k] = v.clone()
            }
        }
    }
    for period in PERIODS {
        for &field in FIELDS {
            let k = format!("{period}.{field}");
            let Some(v) = input.get(&k) else { continue };
            if match field {
                "time" => time(v),
                "weekday" => v.as_u64().is_some_and(|d| d < 7),
                "provider" => choice(v, PROVIDERS),
                "model" => text(v, 200),
                "prompt" => text(v, 6000),
                "effort" => v.is_null() || choice(v, LEVELS),
                _ => false,
            } {
                clean[k] = v.clone()
            }
        }
    }
    clean
}

pub fn portable_settings(input: &Value) -> Value {
    let mut result = sanitize_settings(input);
    for &map in MAPS {
        for &provider in PROVIDERS {
            result[format!("{map}.{provider}")] = input[map][provider].clone();
        }
    }
    for &period in PERIODS {
        for &field in FIELDS {
            result[format!("{period}.{field}")] = input["schedules"][period][field].clone();
        }
    }
    let excluded = input["excludedAnalysisTypes"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for &kind in ANALYSIS {
        result[format!("extract.{kind}")] = (!excluded.iter().any(|v| v == kind)).into()
    }
    result["excludedCustomTypes"] = excluded
        .iter()
        .filter(|v| v.as_str().is_some_and(|s| s.starts_with("custom:")))
        .cloned()
        .collect();
    sanitize_settings(&result)
}

pub(super) fn merge_settings(
    local: &Value,
    remote: Option<&Value>,
    baseline: Option<&BTreeMap<String, String>>,
    restore: bool,
) -> Option<Value> {
    let Some(remote) = remote else {
        return (!restore).then(|| local.clone());
    };
    let mut merged = remote.clone();
    if let Some(base) = baseline {
        for k in local
            .as_object()
            .unwrap()
            .keys()
            .chain(remote.as_object().unwrap().keys())
            .chain(base.keys())
        {
            let left = local.get(k).map(super::revision);
            let right = remote.get(k).map(super::revision);
            if left.as_ref() != base.get(k) && right.as_ref() == base.get(k) {
                if let Some(v) = local.get(k) {
                    merged[k] = v.clone()
                } else {
                    merged.as_object_mut().unwrap().remove(k);
                }
            }
        }
    }
    Some(merged)
}

pub(super) fn apply(
    current: &Value,
    remote: &Value,
    expected: &Value,
) -> crate::Result<Option<Value>> {
    let malformed = |v: &Value| !v.is_null() && !v.is_object();
    if MAPS.iter().any(|&map| malformed(&current[map]))
        || malformed(&current["schedules"])
        || PERIODS.iter().any(|&p| malformed(&current["schedules"][p]))
    {
        return Err(crate::Error::Inconsistent);
    }
    let local = portable_settings(current);
    let mut next = current.clone();
    let mut sanitized = sanitize_settings(remote);
    let changes = sanitized.as_object_mut().unwrap();
    changes.retain(|k, v| local.get(k) == expected.get(k) && local.get(k) != Some(v));
    if changes.is_empty() {
        return Ok(None);
    }
    // B3 applies built-in switches in analysisTypes order before custom types.
    // The order of the JSON keys in a canonical archive is different.
    let mut excluded: IndexSet<&str> = current["excludedAnalysisTypes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for &kind in ANALYSIS {
        if let Some(change) = changes.remove(&format!("extract.{kind}")) {
            if change == false {
                excluded.insert(kind);
            } else {
                excluded.shift_remove(kind);
            }
        }
    }
    let custom = changes.remove("excludedCustomTypes");
    if let Some(values) = custom.as_ref().and_then(Value::as_array) {
        excluded.retain(|s| !s.starts_with("custom:"));
        excluded.extend(values.iter().filter_map(Value::as_str));
    }
    next["excludedAnalysisTypes"] = excluded.into_iter().map(Value::from).collect();
    for (k, v) in changes.iter() {
        if let Some((group, field)) = k.split_once('.') {
            if PERIODS.contains(&group) {
                if v.is_null() {
                    if let Some(schedule) = next["schedules"][group].as_object_mut() {
                        schedule.remove(field);
                    }
                } else {
                    next["schedules"][group][field] = v.clone()
                }
            } else {
                next[group][field] = v.clone()
            }
        } else {
            next[k] = v.clone()
        }
    }
    let assistant = next["assistantProvider"].as_str().unwrap_or("openai");
    next["assistantModel"] = next["assistantModels"][assistant].clone();
    let empty = |v: &Value| {
        v.as_str()
            .is_none_or(|s| s.trim_matches(js_space).is_empty())
    };
    if empty(&next["assistantModel"]) {
        next["assistantEnabled"] = false.into()
    }
    if empty(&next["models"][next["provider"].as_str().unwrap_or("openai")]) {
        next["autoIndex"] = false.into()
    }
    if empty(&next["cleanupModel"]) {
        next["dictationCleanup"] = false.into()
    }
    for &period in PERIODS {
        if empty(&next["schedules"][period]["model"]) {
            next["schedules"][period]["enabled"] = false.into()
        }
    }
    if next["summaryPrompt"]
        .as_str()
        .is_some_and(crate::providers::is_default_summary_prompt)
    {
        next["summaryPrompt"] = crate::providers::summary_prompt(&next).into();
    }
    Ok(Some(next))
}
