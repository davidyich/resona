use resona_assistant::{
    Analysis, AnalysisPolicy, ChatRequest, Error, Provider, Result, analysis_notes,
    compact_description,
};
use resona_library::{Entry, Library};
use serde_json::{Value, json};
use std::{cell::RefCell, fs, process::Command};

struct Script {
    calls: RefCell<Vec<Value>>,
    answers: Vec<Value>,
}
impl Script {
    fn new(answers: Vec<Value>) -> Self {
        Self {
            calls: RefCell::default(),
            answers,
        }
    }
}
impl Provider for Script {
    fn send(&self, r: ChatRequest<'_>) -> Result<Value> {
        assert_eq!(r.endpoint, "https://api.deepseek.com");
        assert_eq!(r.timeout.as_secs(), 180);
        let mut body = r.body;
        assert!(!body.to_string().contains("SYNTHETIC_KEY"));
        body["messages"][1]["content"] =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap())?;
        let mut calls = self.calls.borrow_mut();
        let data = self
            .answers
            .get(calls.len())
            .expect("unexpected provider call")
            .to_string();
        calls.push(body);
        Ok(json!({"choices":[{"message":{"content":data}}]}))
    }
}
fn fixture(language: &str) -> Result<(tempfile::TempDir, Library, Entry)> {
    let temp = tempfile::tempdir().unwrap();
    let mut lib = Library::open_writable(temp.path().join("vault"))?;
    lib.update_settings(json!({
        "uiLanguage":language,"provider":"deepseek","keys":{"deepseek":"SYNTHETIC_KEY"},
        "models":{"deepseek":"deepseek-v4-flash"},"effort":{"deepseek":"high"},
        "analysisPrompt":"","summaryPrompt":"Keep proper names","showTasks":true, "showObjects":true,"objectMode":"review",
        "excludedAnalysisTypes":["term"],
        "topicStyles":[{"name":"Clients","key":"custom:clients","icon":"Shapes","color":"green","description":"Legal persons"}]
    }))?;
    lib.create_object(
        json!({"type":"project","id":"atlas","title":"Atlas","aliases":["Project Sky"],"at":0}),
    )?;
    let mut e = Entry::new("meeting", "Recording");
    e.status = "ready".into();
    e.recording_notes = Some("Acme Ltd. https://example.invalid/info".into());
    e.notes = "Intro\n\nPrior generated summary\n\nClosing".into();
    e.extra.insert("titleSource".into(), "default".into());
    e.extra
        .insert("analysisSummary".into(), "Prior generated summary".into());
    e.segments = serde_json::from_value(
        json!([{"channel":"mic","start":17.5,"end":4682,"text":"Ada will review Project Sky today."}]),
    )?;
    Ok((temp, lib, e))
}
fn answer() -> Value {
    json!({"title":"  Project  \n review  today ","description":"## Heading\n- **Project** [review](https://example.invalid)","summary":"Summary one","objects":[
        {"type":"task","title":"Review","line":0,"quote":"Ada will review Project Sky today.","assignee":"Ada","priority":"raised","related":[1,1,0,9,2,3]},
        {"type":"project","title":"Project Sky","line":0,"quote":"Project Sky"},
        {"type":"custom","customType":"ＣＬＩＥＮＴＳ","title":"Acme","source":"recordingNotes","quote":"Acme Ltd."},
        {"type":"person","title":"Phantom","line":0,"quote":"Invented name"},
        {"type":"term","title":"Review","line":0,"quote":"review"},
        {"type":"link","title":"Bad","line":0,"quote":"review","url":"https://example.invalid"},
        {"type":"person","title":"Ada","line":3,"quote":"Ada"},
        {"type":"file","title":"File","line":0,"quote":"review"}
    ]})
}

#[test]
fn no_partial_or_stale_commit_and_manual_metadata_wins() -> Result<()> {
    let (_dir, mut lib, mut e) = fixture("ru")?;
    e.extra.insert("titleSource".into(), "manual".into());
    e.extra.insert("descriptionSource".into(), "manual".into());
    e.description = Some(String::new());
    let id = e.id.clone();
    lib.put(e)?;
    let policy = AnalysisPolicy::from_settings(lib.settings());
    let cancelled = Analysis::prepare(&lib, &id)?;
    assert!(matches!(cancelled.commit(&mut lib), Err(Error::Cancelled)));
    let mut bad = Analysis::prepare(&lib, &id)?;
    assert!(
        bad.advance(
            &Script::new(vec![json!({"summary":"missing objects"})]),
            &policy
        )
        .is_err()
    );
    let mut stale = Analysis::prepare(&lib, &id)?;
    assert!(stale.advance(&Script::new(vec![answer()]), &policy)?);
    lib.update(&id, json!({"notes":"Manual content"}))?;
    assert!(stale.commit(&mut lib).is_err());
    let mut job = Analysis::prepare(&lib, &id)?;
    let mock = Script::new(vec![answer()]);
    assert!(job.advance(&mock, &policy)?);
    job.commit(&mut lib)?;
    let saved = lib.get(&id).unwrap();
    assert_eq!(saved.description.as_deref(), Some(""));
    assert_eq!(saved.title, "Recording");
    assert_eq!(saved.notes, "Manual content");
    let mut pending = saved.extra["suggestions"].clone();
    assert_eq!(pending.as_array().unwrap().len(), 3);
    assert_eq!(pending[0]["related"].as_array().unwrap().len(), 2);
    assert_eq!(pending[0]["assignee"], "Ada");
    assert_eq!(pending[0]["priority"], "raised");
    assert_eq!(pending[1]["existingId"], "atlas");
    assert_eq!(pending[2]["noteQuote"], "Acme Ltd.");
    assert_eq!(
        mock.calls.borrow()[0]["messages"][1]["content"]["userTitle"],
        "Recording"
    );
    lib.update_settings(json!({"objectMode":"automatic"}))?;
    let mut repeated = Analysis::prepare(&lib, &id)?;
    let mut more = answer();
    more["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"person","title":"Ada","line":0,"quote":"Ada"}));
    assert!(repeated.advance(&Script::new(vec![more]), &policy)?);
    repeated.commit(&mut lib)?;
    let after = lib.get(&id).unwrap();
    // beta.16 applySuggestions materializes an empty edge list on pending items.
    pending[1]["related"] = json!([]);
    pending[2]["related"] = json!([]);
    assert_eq!(after.extra["suggestions"], pending);
    assert_eq!(after.objects.len(), 1);
    assert_eq!(after.objects[0]["title"], "Ada");
    assert_eq!(analysis_notes("Intro", None, "Result"), "Intro\n\nResult");
    assert_eq!(
        compact_description("# Title\n- [x] **Hello** [world](https://example.invalid)"),
        "Hello world"
    );
    Ok(())
}

fn normalize_ids(objects: &Value) -> Value {
    let mut s = objects.to_string();
    for (i, obj) in objects.as_array().unwrap().iter().enumerate() {
        s = s.replace(obj["id"].as_str().unwrap(), &format!("id-{i}"));
    }
    serde_json::from_str(&s).unwrap()
}

#[test]
#[ignore = "uses the local beta.16 TypeScript sources via tsx with a mock provider"]
fn beta16_messages_per_chunk_and_final_content_match_in_both_languages() -> Result<()> {
    for (lang, mid) in [
        ("ru", json!({})),
        (
            "en",
            json!({"showObjects":false,"analysisPrompt":"do not change","provider":"openai"}),
        ),
        ("en", json!({"objectMode":"off"})),
    ] {
        let (temp, mut lib, mut e) = fixture(lang)?;
        let mut extra = e.segments[0].clone();
        extra.text = "word ".repeat(4800);
        extra.channel = "system".into();
        e.segments.push(extra);
        let id = e.id.clone();
        lib.put(e)?;
        let replies = vec![
            answer(),
            json!({"summary":"Summary two","objects":[]}),
            json!({"summary":"Combined","description":"**Combined** _overview_"}),
        ];
        let input = json!({"id":id,"entries":lib.entries(),"settings":lib.settings(),"replies":replies,"mid":mid});
        fs::write(
            temp.path().join("request.json"),
            serde_json::to_vec(&input)?,
        )
        .unwrap();
        let out = Command::new("node")
            .args(["--import", "tsx", "tests/analysis.mjs"])
            .arg(temp.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let expected: Value =
            serde_json::from_slice(&fs::read(temp.path().join("response.json")).unwrap())?;
        let mock = Script::new(replies);
        let mut job = Analysis::prepare(&lib, &id)?;
        assert!(!job.advance(&mock, &AnalysisPolicy::from_settings(lib.settings()))?);
        lib.update_settings(mid)?;
        let current = AnalysisPolicy::from_settings(lib.settings());
        assert!(!job.advance(&mock, &current)?);
        assert!(job.advance(&mock, &current)?);
        job.commit(&mut lib)?;
        assert_eq!(mock.calls.borrow().len(), 3);
        for (i, body) in mock.calls.borrow().iter().enumerate() {
            let other = &expected["requests"][i];
            assert_eq!(
                body["messages"][0], other["messages"][0],
                "system {lang} {i}"
            );
            assert_eq!(
                body["messages"][1]["content"]["utterances"]
                    .as_array()
                    .map(Vec::len),
                other["messages"][1]["content"]["utterances"]
                    .as_array()
                    .map(Vec::len)
            );
            assert_eq!(body, other, "request {lang} {i}");
        }
        let saved = lib.get(&id).unwrap();
        let result = &expected["result"];
        assert_eq!(saved.title, result["title"]);
        assert_eq!(saved.description.as_deref(), result["description"].as_str());
        assert_eq!(saved.notes, expected["notes"]);
        assert_eq!(saved.extra["analysisSummary"], result["notes"]);
        let items = saved.extra.get("suggestions").cloned().unwrap_or(json!([]));
        assert_eq!(normalize_ids(&items), normalize_ids(&result["objects"]));
    }
    Ok(())
}
