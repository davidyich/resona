//! OpenAI speech transport for explicitly opted-in meetings and notes.
//! A separate process owns the HTTPS connection so stop can interrupt both
//! uploads and blocked reads. Keys and samples travel only over private pipes.
use super::{
    Job,
    pipe::{Pipe, emit, frame, read},
};
use anyhow::{Context, Result, bail, ensure};
use resona_audio::{
    SAMPLE_RATE,
    speech::{CloudDecoder, Span, SpeechError},
    wav_header,
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

const ARG: &str = "--resona-openai-speech";
const ENDPOINT: &str = "https://api.openai.com/v1/audio/transcriptions";
const MAX_SAMPLE_BYTES: usize = 2 * SAMPLE_RATE * 30;
const MAX_RESPONSE: usize = 4 * 1024 * 1024;

#[derive(PartialEq, Eq)]
pub(super) struct Consent {
    key: String,
    model: &'static str,
}

impl Consent {
    pub fn from_settings(settings: &Value) -> Option<Self> {
        if settings["meeting"] != "openai" {
            return None;
        }
        let key = settings["keys"]["openai"].as_str()?.trim();
        if key.is_empty() || key.len() > 8192 || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        let model = match settings["cloudModel"].as_str() {
            None | Some("whisper-1") => "whisper-1",
            Some("gpt-transcribe") => "gpt-transcribe",
            _ => return None,
        };
        Some(Self {
            key: key.into(),
            model,
        })
    }
    pub fn matches(&self, settings: &Value) -> bool {
        Self::from_settings(settings).as_ref() == Some(self)
    }
}

struct Upload {
    boundary: String,
    body: Vec<u8>,
}

fn upload(pcm: &[u8], model: &str, language: &str) -> Result<Upload> {
    ensure!(
        !pcm.is_empty() && pcm.len() <= MAX_SAMPLE_BYTES && pcm.len().is_multiple_of(2),
        "Invalid PCM"
    );
    ensure!(
        resona_library::valid_speech_languages(language)
            && matches!(model, "whisper-1" | "gpt-transcribe"),
        "Unsupported transcription options"
    );
    let boundary = format!("----Resona{}", Uuid::new_v4().simple());
    let mut body = Vec::with_capacity(pcm.len() + 1024);
    write!(
        body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
    )?;
    body.extend_from_slice(&wav_header(pcm.len() / 2)?);
    body.extend_from_slice(pcm);
    let mut field = |name: &str, value: &str| {
        write!(
            body,
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}"
        )
    };
    field("model", model)?;
    if model == "whisper-1" {
        field("response_format", "verbose_json")?;
        field("timestamp_granularities[]", "segment")?;
        if language != "auto" && !language.contains(',') {
            field("language", language)?;
        }
    } else {
        field("response_format", "json")?;
        if language != "auto" {
            for code in language.split(',') {
                field("languages[]", code)?;
            }
        }
    }
    write!(body, "\r\n--{boundary}--\r\n")?;
    Ok(Upload { boundary, body })
}

fn parse(result: &Value, samples: usize) -> Vec<Span> {
    let duration = (samples as f64 * 1000. / SAMPLE_RATE as f64).round() as i64;
    let millis = |value: &Value| {
        value
            .as_f64()
            .filter(|s| s.is_finite())
            .map(|s| ((s * 1000.).round() as i64).clamp(0, duration))
    };
    let mut spans: Vec<_> = result["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let text = row["text"].as_str()?.trim();
            let start = millis(&row["start"])?;
            let end = millis(&row["end"])?.max(start);
            (!text.is_empty()).then(|| Span {
                start,
                end,
                text: text.into(),
            })
        })
        .collect();
    if spans.is_empty()
        && let Some(text) = result["text"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        spans.push(Span {
            start: 0,
            end: duration,
            text: text.into(),
        });
    }
    spans
}

fn serve(
    mut from: impl BufRead,
    mut to: impl Write,
    mut post: impl FnMut(&str, Upload) -> Result<Value>,
) -> Result<()> {
    let (key, model, language): (String, String, String) =
        serde_json::from_slice(&read(&mut from, 16 * 1024)?)?;
    ensure!(
        !key.is_empty() && key.bytes().all(|c| c.is_ascii_graphic()),
        "Invalid OpenAI API key"
    );
    while !from.fill_buf()?.is_empty() {
        let samples = read(&mut from, MAX_SAMPLE_BYTES)?;
        let response = post(&key, upload(&samples, &model, &language)?)?;
        frame(&mut to, &serde_json::to_vec(&json!({"done":response}))?)?;
    }
    Ok(())
}

pub fn openai_worker() -> Option<Result<()>> {
    if std::env::args_os().nth(1)?.to_str() != Some(ARG) {
        return None;
    }
    if cfg!(test) {
        return Some(Err(anyhow::anyhow!("No network in speech tests")));
    }
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let client = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .build()
        .new_agent();
    let request = |key: &str, data: Upload| -> Result<Value> {
        let mut reply = client
            .post(ENDPOINT)
            .header("Authorization", format!("Bearer {key}"))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={}", data.boundary),
            )
            .send(data.body.as_slice())
            .map_err(|_| anyhow::anyhow!("OpenAI transcription request failed"))?;
        ensure!(
            reply.status().is_success(),
            "OpenAI transcription failed (HTTP {})",
            reply.status().as_u16()
        );
        let bytes = reply
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE as u64)
            .read_to_vec()
            .map_err(|_| anyhow::anyhow!("Invalid OpenAI transcription response"))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("Invalid OpenAI transcription response"))
    };
    Some(
        serve(BufReader::new(io::stdin()), io::stdout(), request).inspect_err(|err| {
            let _ = emit(json!({"error":err.to_string()}));
        }),
    )
}

pub(super) struct Worker<'a> {
    job: &'a Job,
    pipe: Pipe,
}

impl<'a> Worker<'a> {
    pub fn new(job: &'a Job, consent: &Consent, language: &str) -> Result<Self> {
        ensure!(
            !cfg!(test) && !job.canceled(),
            "Cloud recognition unavailable"
        );
        let mut pipe = Pipe::start(&std::env::current_exe()?, ARG)?;
        *job.child.lock().unwrap() = Some(Arc::downgrade(&pipe.child));
        ensure!(!job.canceled(), "Canceled");
        frame(
            &mut pipe.sender,
            &serde_json::to_vec(&(&consent.key, consent.model, language))?,
        )?;
        Ok(Self { job, pipe })
    }
    fn request(&mut self, pcm: &[i16]) -> Result<Vec<Span>> {
        ensure!(!self.job.canceled(), "Canceled");
        let mut bytes = Vec::with_capacity(pcm.len() * 2);
        for sample in pcm {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        frame(&mut self.pipe.sender, &bytes)?;
        let result: Value =
            serde_json::from_slice(&read(&mut self.pipe.receiver, MAX_RESPONSE + 256)?)?;
        ensure!(!self.job.canceled(), "Canceled");
        if let Some(reason) = result["error"].as_str() {
            bail!("{}", reason);
        }
        Ok(parse(
            result.get("done").context("Missing OpenAI transcript")?,
            pcm.len(),
        ))
    }
}

impl CloudDecoder for Worker<'_> {
    fn transcribe(&mut self, pcm: &[i16]) -> resona_audio::speech::Result<Vec<Span>> {
        self.request(pcm)
            .map_err(|err| SpeechError::Cloud(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_selection_requires_matching_opt_in_and_key() {
        let mut settings = json!({"meeting":"gigaam4","keys":{"openai":"test-only"}});
        assert!(Consent::from_settings(&settings).is_none());
        settings["meeting"] = "openai".into();
        let approved = Consent::from_settings(&settings).unwrap();
        assert_eq!(approved.model, "whisper-1");
        settings["cloudModel"] = "gpt-transcribe".into();
        assert!(!approved.matches(&settings));
        settings["keys"]["openai"] = "  ".into();
        assert!(Consent::from_settings(&settings).is_none());
        settings["keys"]["openai"] = "test\r\nX-Header: value".into();
        assert!(Consent::from_settings(&settings).is_none());
    }
    #[test]
    fn mock_transport_checks_wav_framing_both_form_dialects_and_retry_policy() -> Result<()> {
        for model in ["whisper-1", "gpt-transcribe"] {
            for language in [
                "ru", "en", "auto", "uk", "zh", "es", "pt", "ru,en", "zh,es,pt",
            ] {
                let mut input = vec![];
                frame(
                    &mut input,
                    &serde_json::to_vec(&("test-only", model, language))?,
                )?;
                let pcm = [0, 128, 255, 127, 42, 0];
                frame(&mut input, &pcm)?;
                let mut output = vec![];
                let mut calls = 0;
                serve(&input[..], &mut output, |key, upload| {
                    calls += 1;
                    assert_eq!(key, "test-only");
                    let data = &upload.body;
                    let begin = data.windows(4).position(|v| v == b"RIFF").unwrap();
                    assert_eq!(data[begin..begin + 44], wav_header(3)?);
                    assert_eq!(data[begin + 44..begin + 50], pcm);
                    let body = String::from_utf8_lossy(data);
                    assert!(!body.contains("test-only"));
                    assert!(body.ends_with(&format!("--{}--\r\n", upload.boundary)));
                    assert!(body.contains(&format!("name=\"model\"\r\n\r\n{model}")));
                    if model == "whisper-1" {
                        assert!(
                            body.contains("verbose_json")
                                && body.contains("timestamp_granularities[]")
                        );
                        assert_eq!(
                            body.contains("name=\"language\""),
                            language != "auto" && !language.contains(',')
                        );
                        assert!(!body.contains("languages[]"));
                    } else {
                        assert_eq!(
                            body.matches("languages[]").count(),
                            if language == "auto" {
                                0
                            } else {
                                language.split(',').count()
                            }
                        );
                        if language != "auto" {
                            for code in language.split(',') {
                                assert!(
                                    body.contains(&format!(
                                        "name=\"languages[]\"\r\n\r\n{code}\r\n"
                                    ))
                                );
                            }
                        }
                        assert!(body.contains("name=\"response_format\"\r\n\r\njson"));
                        assert!(!body.contains("timestamp_granularities[]"));
                    }
                    Ok(json!({"text":"test"}))
                })?;
                let reply: Value = serde_json::from_slice(&read(&mut &output[..], 128)?)?;
                assert_eq!(reply["done"]["text"], "test");
                assert_eq!(calls, 1);
                frame(&mut input, &pcm)?;
                let mut attempts = 0;
                assert!(
                    serve(&input[..], vec![], |_, _| {
                        attempts += 1;
                        bail!("HTTP 403")
                    })
                    .is_err()
                );
                assert_eq!(attempts, 1);
            }
        }
        Ok(())
    }
    #[test]
    fn response_clamps_offsets_filters_empty_segments_and_uses_whole_text_if_needed() {
        let data = json!({"segments":[
            {"start":-0.8,"end":0.0286,"text":"  one  "},
            {"start":0.125,"end":0.1,"text":"two"},
            {"start":0.28,"end":9.2,"text":"three"},
            {"start":0.9,"end":1.0,"text":" "},
            {"end":0.4,"text":"bad"}
        ],"text":"fallback"});
        let spans = parse(&data, 16000);
        assert_eq!(
            spans
                .iter()
                .map(|s| (s.text.as_str(), s.start, s.end))
                .collect::<Vec<_>>(),
            [("one", 0, 29), ("two", 125, 125), ("three", 280, 1000)]
        );
        assert_eq!(
            parse(&json!({"text":" whole "}), 16008),
            [Span {
                start: 0,
                end: 1001,
                text: "whole".into()
            }]
        );
        assert!(parse(&json!({"text":" "}), 16000).is_empty());
    }
}
