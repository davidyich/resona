//! Resona assistant, proposals, source selection and recipe jobs.
//! Network work and user-approved writes are separate steps.

use serde::{Deserialize, Serialize};
use serde_json::Value;
mod analysis;
mod chat;
mod context;
mod materials;
mod mentions;
mod proposal;
mod provider;
mod recipes;
mod schedule;
mod summaries;
mod task_tags;
pub use analysis::{Analysis, AnalysisPolicy, analysis_notes, compact_description};
pub use chat::{Prepared, prepare, prepare_in_space, prepare_in_task_space};
pub use context::{Context, MAX_REFERENCES, context};
pub use materials::{summary_materials, web_links};
pub use mentions::{Mention, MentionKind, day_label, match_mentions, mention_options};
pub use proposal::{
    CreatedItem, CreationBatch, confirm_document, confirm_proposal, confirm_with_related, document,
};
pub use provider::{
    ChatRequest, HttpProvider, Model, PROVIDERS, Provider, default_model, effort_choices, endpoint,
    http_error, reasoning,
};
pub use recipes::{Recipe, RecipeJob, RecipeOutput, Recipes, Window, valid_recipes};
pub use resona_library::providers::{
    default_analysis_prompt, default_summary_prompt, provider_preferences, summary_prompt,
};
pub use schedule::{DuePeriod, due_period};
pub use summaries::{Summaries, SummaryJob, SummaryOutput, validate_schedules};

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("{0}")]
    Message(&'static str),
    #[error("Could not reach the provider")]
    Connection,
    #[error("Provider returned HTTP {0}")]
    Http(u16),
    #[error(transparent)]
    Library(#[from] resona_library::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("Invalid date or time")]
    Time(#[from] jiff::Error),
    #[error("Cancelled")]
    Cancelled,
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    Ru,
    En,
}
impl Locale {
    pub fn from_settings(settings: &Value) -> Self {
        if settings["uiLanguage"] == "ru" {
            Self::Ru
        } else {
            Self::En
        }
    }
    pub fn t(self, ru: &'static str, en: &'static str) -> &'static str {
        if self == Self::Ru { ru } else { en }
    }
    fn error(self, ru: &'static str, en: &'static str) -> Error {
        Error::Message(self.t(ru, en))
    }
}

fn len(s: &str) -> usize {
    s.encode_utf16().count()
}
fn prefix(s: &str, n: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(n).collect::<Vec<_>>())
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn unfence(s: &str) -> &str {
    let s = s.trim();
    let start = s
        .strip_prefix("```")
        .map(|body| {
            if body
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case("json"))
            {
                &body[4..]
            } else {
                body
            }
        })
        .unwrap_or(s);
    start.strip_suffix("```").unwrap_or(start).trim()
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub history: Vec<Message>,
    #[serde(default)]
    pub references: Vec<Reference>,
    pub note_edit: Option<NoteEdit>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub entry_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteEdit {
    pub entry_id: String,
    pub revision: i64,
    pub notes: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Document {
    pub name: String,
    pub title: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_type: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub truncated: bool,
    pub omitted_sources: usize,
    pub unreadable_sources: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Reply {
    pub answer: String,
    pub sources: Vec<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<Value>,
    #[serde(skip)]
    pub creation: Option<CreationBatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<Document>,
    pub coverage: Coverage,
}
