//! Searchable assistant sources. Only labels and dates are indexed. Body text
//! and attachments are resolved separately after the user submits a question.
use crate::{Locale, Reference, list, string};
use jiff::{Timestamp, tz::TimeZone};
use resona_library::{
    Entry,
    objects::{topic_enabled, type_label},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MentionKind {
    Meeting,
    Note,
    Summary,
    Object,
    File,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    #[serde(flatten)]
    pub reference: Reference,
    pub kind: MentionKind,
    pub title: String,
    pub detail: String,
    pub date: String,
    pub day_key: String,
    search: String,
}

pub fn supports_context_text(file: &Value) -> bool {
    file["size"]
        .as_u64()
        .is_some_and(|size| size <= 1024 * 1024)
        && string(&file["name"])
            .rsplit_once('.')
            .is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "txt" | "md" | "markdown" | "csv" | "tsv" | "srt" | "vtt"
                )
            })
}

fn normalize(value: &str) -> String {
    value
        .nfkc()
        .collect::<String>()
        .to_lowercase()
        .replace('ё', "е")
        .trim()
        .to_owned()
}

pub fn day_label(day: jiff::civil::Date, l: Locale) -> String {
    let month = (day.month() - 1) as usize;
    if l == Locale::Ru {
        let months = [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ];
        format!("{} {} {} г.", day.day(), months[month], day.year())
    } else {
        let months = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        format!("{} {}, {}", months[month], day.day(), day.year())
    }
}

pub(crate) fn eligible(entry: &Entry) -> bool {
    entry.kind != "dictation"
        && entry.status == "ready"
        && entry.extra.get("deleted").is_none_or(|v| v != true)
}

fn object_title(item: &Value) -> &str {
    item["file"]["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| string(&item["title"]))
}

/// Read a selected label without building the searchable catalog. In
/// particular, editing a note only needs the source already open in the UI.
impl Reference {
    pub fn title<'a>(&self, lib: &'a resona_library::Library) -> Option<&'a str> {
        let entry = lib.get(&self.entry_id).filter(|e| eligible(e))?;
        if let Some(id) = &self.topic_id {
            entry
                .objects
                .iter()
                .find(|o| o["id"] == *id && topic_enabled(lib.settings(), o))
                .map(object_title)
        } else {
            (entry.extra.get("objectRecord") != Some(&Value::Bool(true)))
                .then_some(entry.title.as_str())
        }
    }
}

pub fn mention_options(entries: &[&Entry], prefs: &Value) -> Vec<Mention> {
    let l = Locale::from_settings(prefs);
    let zone = TimeZone::system();
    let mut rows = Vec::new();
    for &entry in entries {
        if !eligible(entry) {
            continue;
        }
        let Ok(at) = Timestamp::from_millisecond(entry.created_at) else {
            continue;
        };
        let d = at.to_zoned(zone.clone()).date();
        let date = d.strftime(l.t("%d.%m.%Y", "%m/%d/%Y")).to_string();
        let day_key = d.to_string();
        let dates = format!(
            "{date} {} {day_key} {}",
            day_label(d, l),
            d.strftime("%d.%m.%Y")
        );
        let standalone = entry.extra.get("objectRecord").is_some_and(|v| v == true);
        if !standalone {
            let (kind, detail) = if entry
                .extra
                .get("dayKey")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                let weekly = entry
                    .extra
                    .get("digestKey")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("weekly/"));
                (
                    MentionKind::Summary,
                    if weekly {
                        l.t("Итоги недели", "Weekly summary")
                    } else {
                        l.t("Итоги дня", "Daily summary")
                    },
                )
            } else if entry.kind == "meeting" {
                (MentionKind::Meeting, l.t("Встреча", "Meeting"))
            } else {
                (MentionKind::Note, l.t("Заметка", "Note"))
            };
            rows.push(Mention {
                reference: Reference::entry(&entry.id),
                title: entry.title.clone(),
                kind,
                detail: detail.into(),
                date: date.clone(),
                day_key: day_key.clone(),
                search: normalize(&format!("{} {dates}", entry.title)),
            });
        }
        for item in entry.objects.iter().filter(|o| topic_enabled(prefs, o)) {
            let file = &item["file"];
            let name = string(&item["title"]);
            let title = object_title(item);
            let (kind, label) = if file.is_object() {
                (
                    MentionKind::File,
                    if supports_context_text(file) {
                        l.t("Текст файла", "File text")
                    } else {
                        l.t("Сведения о файле", "File details")
                    },
                )
            } else {
                (
                    MentionKind::Object,
                    item["customType"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            type_label(string(&item["type"]), l == Locale::Ru, true)
                        }),
                )
            };
            let detail = if standalone {
                label.into()
            } else {
                format!("{label} · {}", entry.title)
            };
            let words = [title, name]
                .into_iter()
                .chain(list(&item["aliases"]).iter().filter_map(Value::as_str))
                .chain([dates.as_str()])
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(Mention {
                reference: Reference::object(&entry.id, string(&item["id"])),
                title: title.into(),
                kind,
                detail,
                date: date.clone(),
                day_key: day_key.clone(),
                search: normalize(&words),
            });
        }
    }
    rows
}

/// Return indices into the stable catalog so keyboard navigation and clicks
/// agree even when dates, aliases or displayed names coincide.
pub fn match_mentions(rows: &[Mention], references: &[Reference], query: &str) -> Vec<usize> {
    let needle = normalize(query);
    let excluded = references.iter().collect::<HashSet<_>>();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| r.search.contains(&needle) && !excluded.contains(&r.reference))
        .map(|(i, _)| i)
        .take(50)
        .collect()
}
