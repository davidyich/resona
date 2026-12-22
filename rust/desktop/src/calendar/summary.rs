//! Manual daily summaries follow desktop/analysis.ts. Every request creates
//! a fresh note, leaving scheduled runs untouched.
use super::*;
use crate::{Page, Phase};
use regex::Regex;
use resona_assistant::{Model, Provider};
use resona_library::Entry;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::LazyLock,
};

mod menu;
#[cfg(test)]
mod tests;

fn key_sentences(text: &str) -> String {
    static SENTENCES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^.!?\n]+[.!?]?").unwrap());
    static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Letter}0-9]{4,}").unwrap());
    static DECISION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)решили|срок|договорил|сдела|отправ|готов|задач|следующ|deadline|agreed|decided|action item"
    ).unwrap()
    });

    let mut vocabulary = HashMap::<String, usize>::new();
    let mut frequency = Vec::<usize>::new();
    let phrases = SENTENCES
        .find_iter(text)
        .map(|m| m.as_str().trim())
        .filter(|s| s.encode_utf16().take(3).count() == 3)
        .map(|phrase| {
            let lower = phrase.to_lowercase();
            // The order of addition can decide ties. Match the JS Set iteration order.
            let mut used = HashSet::new();
            let unique = WORDS
                .find_iter(&lower)
                .map(|m| m.as_str())
                .filter(|w| used.insert(*w))
                .map(|word| {
                    let id = *vocabulary.get(word).unwrap_or(&frequency.len());
                    if id == frequency.len() {
                        vocabulary.insert(word.to_owned(), id);
                        frequency.push(0);
                    }
                    frequency[id] += 1;
                    id
                })
                .collect::<Vec<_>>();
            (phrase, unique)
        })
        .collect::<Vec<_>>();
    let mut best = Vec::with_capacity(4);
    for (index, (sentence, tokens)) in phrases.into_iter().enumerate() {
        let weight = tokens
            .iter()
            .map(|&id| (1. + frequency[id] as f64).ln())
            .sum::<f64>();
        let score = weight / (tokens.len().max(1) as f64).sqrt()
            + if DECISION.is_match(sentence) { 4. } else { 0. };
        let pos = best.partition_point(|&(previous, _, _)| previous >= score);
        if pos < 3 {
            best.insert(pos, (score, index, sentence));
            best.truncate(3);
        }
    }
    best.sort_by_key(|(_, index, _)| *index);
    best.into_iter()
        .map(|(_, _, s)| s)
        .collect::<Vec<_>>()
        .join(" ")
}

fn day_title(day: Date, l: Language) -> String {
    let m = month(day, l, false);
    match l {
        Language::En => format!("Summary · {m} {}, {}", day.day(), day.year()),
        Language::Ru => format!("Выжимка · {} {m} {} г.", day.day(), day.year()),
    }
}

fn label(tz: &TimeZone, ms: i64, l: Language) -> String {
    let Some(t) = date_time(tz, ms) else {
        return "Invalid Date".into();
    };
    let (h, m) = (t.hour(), t.minute());
    match l {
        Language::Ru => format!("{h:02}:{m:02}"),
        Language::En => format!(
            "{:02}:{m:02} {}",
            (h + 11) % 12 + 1,
            if h < 12 { "AM" } else { "PM" }
        ),
    }
}

fn included(e: &Entry) -> bool {
    e.extra.get("objectRecord") != Some(&Value::Bool(true))
        && e.extra.get("deleted") != Some(&Value::Bool(true))
}
fn meeting(e: &Entry, day: &Range<i64>) -> bool {
    let end = e
        .extra
        .get("endedAt")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| e.created_at.saturating_add(e.duration as i64));
    e.kind == "meeting"
        && included(e)
        && e.created_at < day.end
        && (e.created_at >= day.start || end > day.start)
}

fn visible(prefs: &Value, topic: &Value) -> bool {
    match topic["type"].as_str() {
        Some("task") => prefs["showTasks"] != false,
        Some("fact") => prefs["showObjects"] == true,
        _ => false,
    }
}

fn provider(prefs: &Value) -> &str {
    prefs["provider"].as_str().unwrap_or("openai")
}

fn has_key(prefs: &Value) -> bool {
    prefs["keys"][provider(prefs)]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
}

struct Material {
    id: String,
    updated: i64,
    created: i64,
    title: String,
    notes: String,
    text: String,
    points: String,
}

struct Daily {
    day: Date,
    tz: TimeZone,
    lang: Language,
    materials: Vec<Material>,
    cloud: Option<(Model, String)>,
}

impl Daily {
    fn prepare(
        day: Date,
        tz: TimeZone,
        lang: Language,
        entries: &[&Entry],
        prefs: &Value,
        ai: bool,
    ) -> anyhow::Result<Self> {
        let range = midnight(&tz, day)..midnight(&tz, day_offset(day, 1));
        let mut materials = entries
            .iter()
            .copied()
            .filter(|e| meeting(e, &range))
            .map(|e| Material {
                id: e.id.clone(),
                updated: e.updated_at,
                created: e.created_at,
                title: e.title.clone(),
                notes: e.notes.clone(),
                text: if !ai && !e.notes.trim().is_empty() {
                    String::new()
                } else {
                    e.segments
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                },
                points: e
                    .objects
                    .iter()
                    .filter(|o| visible(prefs, o))
                    .map(|o| format!("• {}", o["title"].as_str().unwrap_or_default()))
                    .collect::<Vec<_>>()
                    .join("\n"),
            })
            .collect::<Vec<_>>();
        materials.sort_by_key(|e| e.created);
        let cloud = if ai {
            let model = Model::from_settings(prefs, false)?;
            let prompt = resona_assistant::summary_prompt(prefs);
            let instruction=lang.t(
                "Это часть выжимки за день. Верни только текст для одной встречи без заголовка.",
                "This is part of a daily summary. Return just the text for one meeting, without a heading."
            );
            Some((model, format!("{prompt}\n{instruction}")))
        } else {
            None
        };
        Ok(Self {
            day,
            tz,
            lang,
            materials,
            cloud,
        })
    }

    fn run(self, transport: &impl Provider) -> anyhow::Result<Prepared> {
        let mut sections = Vec::new();
        let mut ids = Vec::new();
        let mut revisions = Vec::new();
        for m in self.materials {
            let mut body = if m.notes.trim().is_empty() {
                key_sentences(&m.text)
            } else {
                m.notes.trim().to_owned()
            };
            if !m.points.is_empty() {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(&m.points);
            }
            if body.is_empty() {
                continue;
            }
            if let Some((model, system)) = &self.cloud {
                let mut parts = Vec::new();
                // String.slice in β16 counts UTF-16 code units. A meeting with
                // just notes or objects also makes one request.
                let mut units = m.text.encode_utf16();
                loop {
                    let part = units.by_ref().take(24_000).collect::<Vec<_>>();
                    if part.is_empty() && !parts.is_empty() {
                        break;
                    }
                    let transcript = String::from_utf16_lossy(&part);
                    parts.push(model.chat(transport,system,&json!({
                        "title":m.title,"transcript":transcript,"notes":m.notes,"points":m.points
                    }),180,true)?);
                    if part.len() < 24_000 {
                        break;
                    }
                }
                body = parts.join("\n");
            }
            sections.push(format!(
                "{}  {}\n{body}",
                label(&self.tz, m.created, self.lang),
                m.title
            ));
            ids.push(m.id);
            revisions.push(m.updated);
        }
        anyhow::ensure!(
            !sections.is_empty(),
            "{}",
            self.lang.t(
                "Для выжимки нужны расшифровки или заметки встреч",
                "A summary needs meeting transcripts or notes"
            )
        );
        let mut note = Entry::new("note", &day_title(self.day, self.lang));
        note.notes = sections.join("\n\n");
        note.status = "ready".into();
        note.extra
            .insert("dayKey".into(), self.day.to_string().into());
        note.extra.insert(
            "source".into(),
            if self.cloud.is_some() {
                "Выжимка с ИИ"
            } else {
                "Выжимка за день"
            }
            .into(),
        );
        note.extra.insert("summarySources".into(), json!(&ids));
        Ok(Prepared {
            note,
            sources: ids.into_iter().zip(revisions).collect(),
        })
    }
}

struct Prepared {
    note: Entry,
    sources: Vec<(String, i64)>,
}
impl Prepared {
    fn commit(self, app: &mut Resona, root: PathBuf) -> anyhow::Result<String> {
        let lib = &mut app.profile.library;
        anyhow::ensure!(
            root == lib.root()
                && self.sources.iter().all(|(id, version)| lib
                    .get(id)
                    .is_some_and(|entry| included(entry) && entry.updated_at == *version)),
            "{}",
            app.lang.t(
                "Встречи изменились. Создайте выжимку заново.",
                "The meetings changed. Create the summary again."
            )
        );
        let id = self.note.id.clone();
        lib.put(self.note)?;
        Ok(id)
    }
}

impl Resona {
    pub(super) fn summarize_day(&mut self, ai: bool, cx: &mut Context<Self>) {
        if self.calendar.summary_busy()
            || self.storage.busy()
            || self.archive.busy()
            || self.schedule.busy()
        {
            return;
        }
        let lib = &self.profile.library;
        let root = lib.root().to_path_buf();
        let day = self.calendar.day;
        let daily = match Daily::prepare(
            day,
            TimeZone::system(),
            self.lang,
            &lib.entries(),
            lib.settings(),
            ai,
        ) {
            Ok(daily) => daily,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.calendar.pending_day = Some(day);
        let task = cx.background_spawn(async move {
            #[cfg(test)]
            anyhow::ensure!(!ai, "network disabled in calendar UI tests");
            daily.run(&resona_assistant::HttpProvider::default())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.calendar.pending_day = None;
                match result.and_then(|out| out.commit(app, root)) {
                    Ok(id)
                        if app.phase == Phase::Library
                            && app.page == Page::Calendar
                            && app.calendar.day == day
                            && app.current.is_none()
                            && !app.calendar.has_editor() =>
                    {
                        app.calendar_open(&id, cx)
                    }
                    Ok(_) => {}
                    Err(err) => app.error = Some(err.to_string()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }
}
