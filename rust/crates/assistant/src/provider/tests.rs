use super::*;
use crate::{
    default_analysis_prompt, default_summary_prompt, provider_preferences, summary_prompt,
};
use resona_library::Library;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
};

fn serve(listener: TcpListener, status: u16, body: &str) -> std::io::Result<Value> {
    let (stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut request = BufReader::new(stream);
    let mut lines = request.by_ref().lines();
    let first = lines.next().unwrap()?;
    let path = first.split_whitespace().nth(1).unwrap();
    let mut length = 0usize;
    let mut auth = String::new();
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        let (key, value) = line.split_once(':').unwrap();
        match key.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap(),
            "authorization" => auth = value.trim().to_owned(),
            "content-type" => assert_eq!(value.trim(), "application/json"),
            _ => {}
        }
    }
    assert!(length > 0 && length < 4096);
    let mut bytes = vec![0; length];
    request.read_exact(&mut bytes)?;
    let address = request.get_ref().local_addr()?;
    write!(
        request.get_mut(),
        "HTTP/1.1 {status} Mock\r\nContent-Length: {}\r\nLocation: http://{address}/redirect\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(json!({"path":path,"authorization":auth,"body":serde_json::from_slice::<Value>(&bytes)?}))
}

fn local_check(model: &Model, status: u16, body: &'static str) -> (Result<String>, Value) {
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let client = HttpProvider {
        local_port: Some(socket.local_addr().unwrap().port()),
        ..Default::default()
    };
    let worker = std::thread::spawn(move || serve(socket, status, body));
    let outcome = model.check(&client);
    (outcome, worker.join().unwrap().unwrap())
}

#[test]
#[ignore = "uses the pinned beta16 TypeScript sources through Node and an isolated loopback server"]
fn beta16_models_prompts_and_probe_requests() {
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/providers.mjs"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let fixture: Value = serde_json::from_slice(&output.stdout).unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut library = Library::open_writable(root.path().join("vault")).unwrap();
    library.update_settings(fixture["initial"].clone()).unwrap();
    for item in fixture["migrations"].as_array().unwrap() {
        library.update_settings(item["patch"].clone()).unwrap();
        let reread = Library::open(library.root()).unwrap();
        assert_eq!(
            provider_preferences(reread.settings(), &Value::Null),
            item["expected"]
        );
    }
    for p in fixture["prompts"].as_array().unwrap() {
        let lang = p["lang"].as_str().unwrap();
        assert_eq!(default_analysis_prompt(lang), p["analysis"]);
        assert_eq!(default_summary_prompt(lang), p["summary"]);
        assert_eq!(
            summary_prompt(
                &json!({"uiLanguage":lang,"summaryPrompt":default_summary_prompt("ru")})
            ),
            p["summary"]
        );
        assert_eq!(
            summary_prompt(&json!({"uiLanguage":lang,"summaryPrompt":"Custom"})),
            "Custom"
        );
    }
    for (i, c) in fixture["checks"].as_array().unwrap().iter().enumerate() {
        let id = c["provider"].as_str().unwrap();
        let model = c["model"].as_str().unwrap();
        assert_eq!(json!(effort_choices(id, model)), c["choices"]);
        let prefs = json!({
            "uiLanguage":c["lang"],"provider":id,"assistantProvider":id,
            "models":{(id):model},"assistantModels":{(id):model},
            "effort":{(id):c["effort"]},"assistantEffort":{(id):c["effort"]},
            "keys":{(id):format!("synthetic-{id}"),"passphrase":"synthetic-private"},
            "analysisPrompt":"PRIVATE PROMPT","recordingNotes":"PRIVATE NOTES"
        });
        let model = Model::from_settings(&prefs, i % 2 == 0).unwrap();
        let (outcome, request) =
            local_check(&model, 200, r#"{"choices":[{"message":{"content":"OK"}}]}"#);
        assert!(outcome.unwrap().contains(model.name()));
        let expected = &c["request"];
        let url = url::Url::parse(expected["url"].as_str().unwrap()).unwrap();
        assert_eq!(
            format!("{}/chat/completions", endpoint(id).unwrap()),
            expected["url"]
        );
        assert_eq!(request["path"], url.path());
        assert_eq!(request["authorization"], expected["authorization"]);
        assert_eq!(request["body"], expected["body"]);
        assert!(!request["body"].to_string().contains("PRIVATE"));
    }
}

#[test]
fn redirected_rejected_or_truncated_probes_do_not_expose_secrets() {
    let settings = json!({"keys":{"openai":"synthetic-no-leak"}});
    let model = Model::from_settings(&settings, false).unwrap();
    for status in [302, 400, 401, 402, 403, 404, 429, 500] {
        let (outcome, _) = local_check(&model, status, "synthetic-no-leak");
        let text = outcome.unwrap_err().to_string();
        assert!(!text.contains("synthetic-no-leak"));
        assert_eq!(text, http_error(status, Locale::En).to_string());
    }
    let (outcome, _) = local_check(
        &model,
        200,
        r#"{"choices":[{"message":{"content":"yes"},"finish_reason":"length"}]}"#,
    );
    assert!(outcome.unwrap_err().to_string().contains("truncated"));
}
