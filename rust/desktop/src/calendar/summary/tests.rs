use super::{Daily, Date, Entry, Language, Provider, TimeZone, Value, json};
use std::cell::RefCell;

#[derive(Default)]
struct Offline(RefCell<Vec<Value>>);
impl Provider for Offline {
    fn send(&self, request: resona_assistant::ChatRequest<'_>) -> resona_assistant::Result<Value> {
        assert_eq!(request.endpoint, "https://api.openai.com/v1");
        assert_eq!(request.timeout.as_secs(), 180);
        let mut body = request.body;
        body["messages"][1]["content"] =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap())?;
        let mut requests = self.0.borrow_mut();
        requests.push(body);
        Ok(json!({"choices":[{"message":{"content":format!("Answer {}",requests.len())}}]}))
    }
}

#[test]
fn daily_summaries_and_requests_match_beta16() -> anyhow::Result<()> {
    let reference: Value = serde_json::from_str(include_str!("reference.json"))?;
    let entries: Vec<Entry> = serde_json::from_value(reference["entries"].clone())?;
    let entries = entries.iter().collect::<Vec<_>>();
    let day: Date = reference["day"].as_str().unwrap().parse()?;
    let results = reference["results"].as_array().unwrap();
    assert_eq!(results.len(), 10);
    for case in results {
        let mut prefs = case["prefs"].clone();
        prefs["keys"] = json!({"openai":"offline-fixture"});
        let lang = if prefs["uiLanguage"] == "ru" {
            Language::Ru
        } else {
            Language::En
        };
        let job = Daily::prepare(
            day,
            TimeZone::UTC,
            lang,
            &entries,
            &prefs,
            case["ai"] == true,
        )?;
        let transport = Offline::default();
        let note = job.run(&transport)?.note;
        assert_eq!(note.title, case["expected"]["title"]);
        assert_eq!(note.notes, case["expected"]["notes"]);
        assert_eq!(
            note.extra["summarySources"],
            case["expected"]["summarySources"]
        );
        assert_eq!(note.extra["dayKey"], reference["day"]);
        assert_eq!(json!(transport.0.into_inner()), case["requests"]);
    }
    Ok(())
}

#[test]
fn split_long_transcripts_at_utf16_boundaries() -> anyhow::Result<()> {
    let reference: Value = serde_json::from_str(include_str!("reference.json"))?;
    let mut entry: Entry = serde_json::from_value(reference["entries"][3].clone())?;
    entry.segments[0].text = "📚".repeat(12_000) + "Review";
    let prefs = json!({"provider":"openai","keys":{"openai":"offline-fixture"}});
    let transport = Offline::default();
    let job = Daily::prepare(
        "2026-03-05".parse()?,
        TimeZone::UTC,
        Language::En,
        &[&entry],
        &prefs,
        true,
    )?;
    let notes = job.run(&transport)?.note.notes;
    assert!(notes.ends_with("Answer 1\nAnswer 2"));
    let requests = transport.0.borrow();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1]["messages"][1]["content"]["transcript"],
        "Review"
    );
    Ok(())
}

#[test]
fn empty_meeting_cannot_produce_a_summary() {
    let daily = Daily::prepare(
        "2026-03-05".parse().unwrap(),
        TimeZone::UTC,
        Language::En,
        &[],
        &json!({}),
        false,
    )
    .unwrap();
    assert!(daily.run(&Offline::default()).is_err());
}
