use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::{Error, Result, topic};

pub(crate) const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub(crate) fn uuid(id: &str) -> bool {
    id.len() == 36 && Uuid::try_parse(id).is_ok()
}

pub(crate) fn audio_name(name: &str) -> bool {
    name.strip_prefix("mic-")
        .or_else(|| name.strip_prefix("system-"))
        .and_then(|n| n.strip_suffix(".flac"))
        .is_some_and(|n| n.len() == 6 && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn channel(name: &str) -> bool {
    matches!(name, "system" | "mic")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub name: String,
    pub channel: String,
    pub start: f64,
    pub samples: usize,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    pub channel: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The original document is extensible. Keep unrecognized fields on every level
/// so editing a title cannot lose speaker tags, recipe metadata or future fields.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub duration: f64,
    pub status: String,
    pub tracks: Vec<Track>,
    pub segments: Vec<Segment>,
    pub objects: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Entry {
    pub fn new(kind: &str, title: &str) -> Self {
        let time = now();
        Self {
            id: Uuid::new_v4().to_string(),
            kind: kind.into(),
            title: title.into(),
            notes: String::new(),
            recording_notes: None,
            description: None,
            created_at: time,
            updated_at: time,
            duration: 0.0,
            status: "recording".into(),
            tracks: vec![],
            segments: vec![],
            objects: vec![],
            extra: Map::new(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let fields = &self.extra;
        if !uuid(&self.id)
            || !(-MAX_SAFE..=MAX_SAFE).contains(&self.updated_at)
            || !matches!(self.kind.as_str(), "meeting" | "note" | "dictation")
            || self
                .recording_notes
                .as_ref()
                .is_some_and(|n| n.encode_utf16().count() > 12000)
            || fields.get("recordingMentions").is_some_and(|marks| {
                !crate::valid_recording_mentions(
                    self.recording_notes.as_deref().unwrap_or(""),
                    marks,
                )
            })
            || self
                .description
                .as_ref()
                .is_some_and(|n| n.encode_utf16().count() > 280)
            || fields
                .get("descriptionSource")
                .is_some_and(|v| !matches!(v.as_str(), Some("manual" | "ai")))
            || fields
                .get("titleSource")
                .is_some_and(|v| !matches!(v.as_str(), Some("default" | "manual" | "ai")))
            || !self.duration.is_finite()
            || self.duration < 0.0
            || ["source", "message", "originalDictation", "analysisSummary"]
                .iter()
                .any(|k| {
                    fields
                        .get(*k)
                        .is_some_and(|v| !v.is_null() && !v.is_string())
                })
            || !self.tracks.iter().all(|t| {
                channel(&t.channel)
                    && audio_name(&t.name)
                    && t.name.starts_with(&t.channel)
                    && (1..=480000).contains(&t.samples)
                    && t.start.is_finite()
                    && t.start >= 0.0
            })
            || !self
                .segments
                .iter()
                .all(|s| channel(&s.channel) && s.start.is_finite() && s.end.is_finite())
            || !self.objects.iter().all(topic::valid)
            || fields
                .get("suggestions")
                .is_some_and(|v| !v.as_array().is_some_and(|a| a.iter().all(topic::valid)))
            || fields
                .get("objectLinks")
                .is_some_and(|v| !topic::valid_links(v))
            || fields.get("objectRecord").is_some_and(|v| {
                !v.is_null()
                    && (v != true
                        || self.kind != "note"
                        || self.objects.len() != 1
                        || self.objects[0]["title"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .is_empty()
                        || !self.tracks.is_empty()
                        || !self.segments.is_empty())
            })
            || fields.get("summarySources").is_some_and(|v| {
                !v.is_null()
                    && !v
                        .as_array()
                        .is_some_and(|a| a.iter().all(|s| s.as_str().is_some_and(uuid)))
            })
            || fields.get("deleted").is_some_and(|v| v != false)
            || fields.keys().any(|k| {
                matches!(
                    k.as_str(),
                    "id" | "kind"
                        | "title"
                        | "notes"
                        | "recordingNotes"
                        | "description"
                        | "createdAt"
                        | "updatedAt"
                        | "duration"
                        | "status"
                        | "tracks"
                        | "segments"
                        | "objects"
                )
            })
            || self.tracks.iter().any(|t| {
                t.extra
                    .keys()
                    .any(|k| matches!(k.as_str(), "name" | "channel" | "start" | "samples"))
            })
            || self.segments.iter().any(|s| {
                s.extra
                    .keys()
                    .any(|k| matches!(k.as_str(), "channel" | "start" | "end" | "text"))
            })
        {
            return Err(Error::InvalidEntry);
        }
        Ok(())
    }

    pub fn transcript(&self) -> String {
        let joined = self
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if self.kind == "dictation" {
            joined.split_whitespace().collect::<Vec<_>>().join(" ")
        } else {
            joined
        }
    }

    pub fn readable_transcript(&self) -> String {
        use std::fmt::Write;
        let mut text = format!(
            "Resona transcript v1: {}\n\n{}\n\nNotes\n-----\n{}\n",
            self.id, self.title, self.notes
        );
        if let Some(notes) = self.recording_notes.as_ref().filter(|n| !n.is_empty()) {
            writeln!(text, "\nRecording notes\n---------------\n{notes}").unwrap();
        }
        text.push_str("\nTranscript\n----------\n");
        for s in &self.segments {
            let time = (s.start / 1000.0).floor() as u64;
            let source = if s.channel == "mic" {
                "Microphone"
            } else {
                "System"
            };
            writeln!(
                text,
                "[{:02}:{:02}:{:02}] {}: {}",
                time / 3600,
                time / 60 % 60,
                time % 60,
                source,
                s.text
            )
            .unwrap();
        }
        text
    }
}
