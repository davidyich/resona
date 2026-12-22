use crate::entry::{channel, uuid};
use serde_json::Value;
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

pub(crate) const MAX_FILE: u64 = 32 * 1024 * 1024;
pub(crate) const MAX_PREVIEW: u64 = 64 * 1024;

// ECMAScript trim() and \s include the byte-order mark and exclude NEXT LINE.
pub(crate) fn js_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

pub(crate) fn fold_whitespace(s: &str) -> String {
    s.split(js_space)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn normalized(s: &str) -> String {
    fold_whitespace(&s.nfkc().collect::<String>())
}

fn limited(v: &Value, n: usize) -> bool {
    v.as_str().is_some_and(|s| s.encode_utf16().count() <= n)
}

fn nonblank(v: &Value, n: usize) -> bool {
    limited(v, n) && !v.as_str().unwrap().trim().is_empty()
}

fn valid_file(f: &Value) -> bool {
    let mime_part = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.+-".contains(&c))
    };
    f["id"].as_str().is_some_and(uuid)
        && nonblank(&f["name"], 255)
        && f["name"].as_str().is_some_and(|s| {
            !matches!(s, "." | "..") && !s.contains(['/', '\\']) && s.chars().all(|c| c >= '\u{20}')
        })
        && f["size"].as_u64().is_some_and(|b| b <= MAX_FILE)
        && f["mime"]
            .as_str()
            .and_then(|s| s.split_once('/'))
            .is_some_and(|(a, b)| mime_part(a) && mime_part(b))
        && f.get("preview").is_none()
}

fn valid_url(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.encode_utf16().count() <= 4096
            && s.split_once("://").is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
            })
            && !s.chars().any(|c| c.is_whitespace() || c == '\\' || c < ' ')
            && url::Url::parse(s).is_ok_and(|url| {
                url.has_host() && url.username().is_empty() && url.password().is_none()
            })
    })
}

fn unique_list(v: &Value, title: Option<&str>) -> bool {
    if v.is_null() {
        return true;
    }
    let Some(list) = v.as_array() else {
        return false;
    };
    let (max, len) = if title.is_some() { (32, 240) } else { (24, 48) };
    let mut keys = HashSet::new();
    if let Some(title) = title {
        keys.insert(normalized(title));
    }
    list.len() <= max
        && list.iter().all(|item| {
            let Some(s) = item.as_str() else { return false };
            if s.contains(',') || s.encode_utf16().count() > len {
                return false;
            }
            let mut key = normalized(s);
            if title.is_none() {
                key = key.trim_start_matches(['#', ' ']).to_string();
            }
            !key.is_empty() && keys.insert(key)
        })
}

fn valid_occurrence(o: &Value) -> bool {
    o["at"].is_number()
        && (o["channel"].is_null() || o["channel"].as_str().is_some_and(channel))
        && o.get("noteQuote").is_none_or(|v| limited(v, 500))
        && (o["related"].is_null()
            || o["related"]
                .as_array()
                .is_some_and(|a| a.len() <= 64 && a.iter().all(|s| limited(s, 128) && s != "")))
        && (o["evidence"].is_null()
            || o["evidence"].as_array().is_some_and(|a| {
                a.len() <= 8
                    && a.iter().all(|v| {
                        v["at"].is_number()
                            && v["channel"].as_str().is_some_and(channel)
                            && nonblank(&v["quote"], 500)
                    })
            }))
}

pub(crate) fn valid_links(v: &Value) -> bool {
    let mut ids = HashSet::new();
    v.as_array().is_some_and(|links| {
        links.iter().all(|link| {
            nonblank(&link["topicId"], 128)
                && ids.insert(&link["topicId"])
                && link.as_object().is_some_and(|m| {
                    m.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "topicId" | "at" | "channel" | "evidence" | "noteQuote" | "related"
                        )
                    })
                })
                && valid_occurrence(link)
        })
    })
}

pub fn valid(o: &Value) -> bool {
    let Some(title) = o["title"].as_str() else {
        return false;
    };
    let kind = o["type"].as_str().unwrap_or_default();
    matches!(
        kind,
        "term" | "person" | "project" | "file" | "link" | "task" | "fact" | "custom"
    ) && o["id"].is_string()
        && o.get("existingId").is_none_or(|v| nonblank(v, 128))
        && (if kind == "file" {
            valid_file(&o["file"])
        } else {
            o.get("file").is_none()
        })
        && (if kind == "link" {
            valid_url(&o["url"])
        } else {
            o.get("url").is_none()
        })
        && valid_occurrence(o)
        && (o["status"].is_null() || (o["status"] != "" && limited(&o["status"], 128)))
        && unique_list(&o["aliases"], Some(title))
        && ["done", "inProgress"]
            .iter()
            .all(|&k| o[k].is_null() || o[k].is_boolean())
        && (o["scheduledAt"].is_null()
            || o["scheduledAt"]
                .as_i64()
                .is_some_and(|d| d.unsigned_abs() <= 253402300799999))
        && (o["durationMinutes"].is_null()
            || matches!(
                o["durationMinutes"].as_u64(),
                Some(15 | 30 | 45 | 60 | 90 | 120 | 180 | 240)
            ))
        && (o["priority"].is_null()
            || matches!(
                o["priority"].as_str(),
                Some("low" | "normal" | "raised" | "high")
            ))
        && unique_list(&o["tags"], None)
        && (o["assignee"].is_null() || limited(&o["assignee"], 120))
        && (kind != "custom" || nonblank(&o["customType"], 60))
        && (o["description"].is_null() || limited(&o["description"], 3000))
        && (o["origin"].is_null() || matches!(o["origin"].as_str(), Some("manual" | "analysis")))
}
