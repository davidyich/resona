//! Synthetic speech parity runner. Never opens a user profile or an audio device.
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use resona_audio::{
    Channel, Kind, Track, encode, pcm_from_le,
    speech::{
        Backend, ModelId, ModelStore, Models, Recognizer, Recording, Segment, native::Runtime,
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Instant,
};

#[derive(Serialize)]
struct Timing {
    #[serde(flatten)]
    data: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    transcript: Option<Vec<Segment>>,
}

#[derive(Serialize)]
struct Report<'a> {
    #[serde(flatten)]
    conditions: Value,
    #[serde(rename = "timingsMs")]
    timings: Timings<'a>,
}

#[derive(Serialize)]
struct Timings<'a> {
    first: &'a Timing,
    repeats: &'a [Timing],
}

fn dictation_report(
    report: &Report<'_>,
    warm: f64,
    text: &str,
    reference: Option<&Value>,
) -> Timing {
    let rows = &report.timings;
    let mut result = report.conditions.clone();
    result["warmMs"] = json!(warm);
    result["text"] = json!(text);
    if let Some(transcript) = &rows.first.transcript {
        result["transcriptHash"] = rows.first.data["transcriptHash"].clone();
        result["checkedPasses"] = json!(rows.repeats.len() + 1);
        if let Some(reference) = reference {
            assert_eq!(reference["transcript"], json!(transcript));
            for key in ["model", "transcriptHash", "text", "checkedPasses"] {
                assert_eq!(
                    reference[key], result[key],
                    "Different dictation result {key}"
                );
            }
        }
    }
    result["coldToTextMs"] = json!(warm + rows.first.data["total"].as_f64().unwrap());
    result["timingsMs"] = json!({});
    result.as_object_mut().unwrap().remove("referenceMatched");
    for (field, key) in [
        ("vad", "vad"),
        ("asr", "asr"),
        ("separation", "separation"),
        ("total", "toInsert"),
    ] {
        let mut values: Vec<_> = rows
            .repeats
            .iter()
            .map(|t| t.data[field].as_f64().unwrap())
            .collect();
        values.sort_by(f64::total_cmp);
        let percentile = |p: usize| values[(p * values.len()).div_ceil(100) - 1];
        result["timingsMs"][key] = json!({
            "first":rows.first.data[field], "p50":percentile(50), "p95":percentile(95)
        });
    }
    if let Some(baseline) = reference {
        for key in [
            "os",
            "arch",
            "cpu",
            "backend",
            "device",
            "mode",
            "sampleMs",
            "iterations",
        ] {
            assert_eq!(
                baseline[key], result[key],
                "Different dictation benchmark condition {key}"
            );
        }
        let original = &baseline["timingsMs"]["toInsert"];
        result["baseline"] = json!({
            "warmMs":baseline["warmMs"], "toInsert":original,
            "coldToTextMs": baseline["warmMs"].as_f64().unwrap()+original["first"].as_f64().unwrap(),
            "medianRatio":original["p50"].as_f64().unwrap() / result["timingsMs"]["toInsert"]["p50"].as_f64().unwrap(),
        });
    }
    // Keep Segment's field order in the exported JSON so that the digest
    // can also be recomputed by the reference's JSON.stringify.
    Timing {
        data: result,
        transcript: rows.first.transcript.clone(),
    }
}

fn recognizer<'a>(
    runtime: &'a Runtime,
    paths: Models,
    backend: Backend,
    standard: &Path,
) -> Recognizer<'a> {
    let mut job = Recognizer::new(runtime, paths, backend, "ru");
    if backend == Backend::Cuda {
        job.set_activity_bundle(standard.to_owned());
    }
    job
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(result) = resona_audio::speech::activity_worker() {
        return result.map_err(Into::into);
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = dir.ancestors().nth(3).unwrap();
    let artifacts = root.join(".artifacts");
    let models = env::var_os("RESONA_MODELS")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| artifacts.join("models"));
    let options: Vec<_> = env::args().skip(1).collect();
    let flag = |name| options.iter().any(|arg| arg == name);
    let value = |name: &str| options.iter().find_map(|arg| arg.strip_prefix(name));
    let meeting = flag("--meeting");
    let fresh = flag("--fresh-recognizer");
    if fresh && !meeting {
        return Err("--fresh-recognizer is only valid for a meeting".into());
    }
    let minutes: usize = value("--minutes=").unwrap_or("60").parse()?;
    let repeats: usize = value("--iterations=")
        .unwrap_or(if meeting { "2" } else { "20" })
        .parse()?;
    assert!((1..=60).contains(&minutes) && (usize::from(!meeting)..=1000).contains(&repeats));
    let voice: Value = serde_json::from_slice(&fs::read(root.join("assets/voice-test.json"))?)?;
    let compressed = STANDARD.decode(voice["ru"].as_str().unwrap())?;
    let mut raw = vec![];
    GzDecoder::new(&compressed[..]).read_to_end(&mut raw)?;
    let pcm = pcm_from_le(&raw)?;
    let flac = encode(&pcm)?;
    let library = tempfile::tempdir_in(dir)?;
    let tracks: Vec<_> = (0..if meeting { minutes * 15 } else { 1 })
        .map(|i| {
            let channel = if i % 2 == 0 {
                Channel::Mic
            } else {
                Channel::System
            };
            let name = format!(
                "{}-{i:06}.flac",
                if channel == Channel::Mic {
                    "mic"
                } else {
                    "system"
                }
            );
            fs::write(library.path().join(&name), &flac).unwrap();
            Track {
                channel,
                name,
                start: (i * 4000) as f64,
                samples: pcm.len(),
            }
        })
        .collect();
    let entry = Recording {
        tracks: &tracks,
        duration: if meeting {
            (minutes * 60000) as f64
        } else {
            pcm.len() as f64 / 16.0
        },
        kind: if meeting {
            Kind::Meeting
        } else {
            Kind::Dictation
        },
    };
    let reference = if let Some(name) = value("--reference=") {
        let content = fs::read(artifacts.join(name))?;
        let reference: Value = serde_json::from_slice(
            content
                .strip_prefix(&[0xEF, 0xBB, 0xBF])
                .unwrap_or(&content),
        )?;
        Some(reference)
    } else {
        None
    };
    let expected_meeting = if let Some(reference) = reference.as_ref().filter(|_| meeting) {
        let row = &reference["timingsMs"]["first"];
        Some((
            serde_json::from_value::<Vec<Segment>>(row["transcript"].clone())?,
            row["transcriptHash"].as_str().unwrap().to_owned(),
        ))
    } else {
        None
    };
    let cuda = cfg!(windows) && meeting && !flag("--cpu") && !flag("--vulkan");
    let standard = if cfg!(target_os = "macos") {
        root.join("node_modules/@transcribe-cpp/darwin-arm64-metal")
    } else {
        root.join("node_modules/@transcribe-cpp/win32-x64-cpu-vulkan")
    };
    let store = ModelStore::new(&models);
    let backend = Backend::gigaam4(
        entry.kind,
        cfg!(windows),
        cuda,
        flag("--cpu").then_some(Backend::Cpu),
    );
    // Exercise the same CUDA verification and device selection as the
    // desktop. The standard library lives in node_modules in this fixture.
    let prepare = || -> Result<(Models, Runtime), Box<dyn std::error::Error>> {
        let mut paths = store.models(ModelId::Gigaam4, true, meeting)?;
        if paths.silero.is_none()
            || (meeting && !flag("--no-speakers") && paths.sortformer.is_none())
        {
            return Err("Missing isolated Silero or Sortformer weights".into());
        }
        if flag("--no-speakers") {
            paths.sortformer = None;
        }
        let runtime = if cuda {
            let (runtime, selected) = Runtime::for_model(&store, ModelId::Gigaam4, entry.kind)?;
            if selected != backend {
                return Err("The app did not select CUDA for this meeting".into());
            }
            runtime
        } else {
            Runtime::verified_for(&standard, entry.kind, backend)?
        };
        Ok((paths, runtime))
    };
    let begin = Instant::now();
    let (paths, mut runtime) = prepare()?;
    if flag("--devices") {
        for device in runtime.devices()? {
            eprintln!("{device:?}");
        }
        return Ok(());
    }
    let mut job = recognizer(&runtime, paths, backend, &standard);
    if !meeting {
        job.warm()?;
    }
    let warm = begin.elapsed().as_secs_f64() * 1000.0;
    let mut text = String::new();
    let mut timings = Vec::new();
    let mut hash = None;
    for iteration in 0..=repeats {
        let start = if iteration == 0 && meeting {
            begin
        } else if fresh {
            // Each desktop meeting has its own runtime and ASR sessions.
            drop(job);
            drop(runtime);
            let start = Instant::now();
            let (paths, next) = prepare()?;
            runtime = next;
            job = recognizer(&runtime, paths, backend, &standard);
            start
        } else {
            Instant::now()
        };
        let before = job.timings();
        #[cfg(feature = "test-channel")]
        if meeting {
            job.measure_meeting(backend);
        }
        let mut last = 0.0;
        let result = job.recognize(
            entry,
            |name| Ok(fs::read(library.path().join(name))?),
            &AtomicBool::new(false),
            |p| {
                assert!(p >= last && p <= 1.0);
                last = p;
            },
        )?;
        let encoded = serde_json::to_vec(&result)?;
        fs::write(library.path().join("segments.json"), &encoded)?;
        if !meeting {
            let inserted = result
                .iter()
                .flat_map(|s| s.text.split_whitespace())
                .collect::<Vec<_>>()
                .join(" ");
            if iteration == 0 {
                text = inserted;
            } else {
                assert_eq!(text, inserted);
            }
        }
        let total = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(last, 1.0);
        #[cfg(feature = "test-channel")]
        let measured = job.take_measurement();
        let device = job.device().ok_or("No speech device")?;
        assert!(
            !cuda || device.kind == "cuda",
            "CUDA fallback invalidates this run"
        );
        let digest = format!("{:x}", Sha256::digest(&encoded));
        let words = [Channel::Mic, Channel::System].map(|channel| {
            result
                .iter()
                .filter(|s| s.channel == channel)
                .flat_map(|s| {
                    s.text
                        .to_lowercase()
                        .split(|c: char| !c.is_alphabetic())
                        .filter(|w| !w.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        });
        let after = job.timings();
        let timing = json!({
            "iteration":iteration,"backend":device.kind, "device":device.name,
            "workers":job.session_count(), "freeAtLoad":device.free, "totalMemory":device.total,
            "parallel":job.stages.parallel,"separationBackend":job.stages.separation_backend,
            "segments":result.len(), "transcriptHash":digest, "total":total,
            "encode":after.0-before.0, "decode":after.1-before.1,
            "vad":job.stages.vad, "asr":job.stages.asr, "separation":job.stages.separation, "flac":job.stages.flac,
            "words":words[0].len()+words[1].len(),
            "textHash":format!("{:x}",Sha256::digest(serde_json::to_vec(&words)?)),
            "realTimeSpeed":entry.duration/total,
        });
        #[cfg(feature = "test-channel")]
        if meeting {
            let stats = measured.ok_or("Missing Test measurement")?;
            assert!((stats.encode_ms - (after.0 - before.0)).abs() < 0.01);
            assert!((stats.decode_ms - (after.1 - before.1)).abs() < 0.01);
            assert!(stats.peak_rss() > 0);
            assert!(stats.parallel > 0);
            assert_eq!(stats.recognize_ms, job.stages.asr);
            assert_eq!(stats.vad_ms, job.stages.vad);
            assert_eq!(stats.separation_ms, job.stages.separation);
            assert_eq!(stats.separation_backend, job.stages.separation_backend);
            eprintln!(
                "Test devices: {:?}, fallback: {:?}, peak process RSS: {} B",
                stats.devices,
                stats.fallback,
                stats.peak_rss()
            );
        }
        eprintln!("{timing}");
        if let Some((expected, expected_digest)) = &expected_meeting {
            if let Some((i, (a, b))) = expected
                .iter()
                .zip(&result)
                .enumerate()
                .find(|(_, (a, b))| a != b)
            {
                return Err(format!("Mismatch at segment {i}, expected {a:?}, got {b:?}").into());
            }
            assert_eq!(expected.len(), result.len());
            assert_eq!(&digest, expected_digest);
        }
        for track in &tracks {
            assert!(result.iter().any(|s| s.channel == track.channel
                && s.start >= track.start - 250.0
                && s.start < track.start + 4000.0));
        }
        assert!(result.iter().any(|s| s.text.to_lowercase().contains("утр")));
        assert_eq!(hash.get_or_insert(digest.clone()), &digest);
        timings.push(Timing {
            data: timing,
            transcript: flag("--transcript").then_some(result),
        });
    }
    let cpu = runtime
        .devices()?
        .into_iter()
        .find(|d| d.kind == "cpu")
        .ok_or("Missing CPU")?;
    let report = Report {
        conditions: json!({
            "model":"gigaam4", "sampleMs":entry.duration, "iterations":repeats,
            "freshRecognizer":fresh,
            "referenceMatched":reference.is_some(),
            "os":if cfg!(windows) { "win32" } else { "darwin" },
            "arch":if cfg!(target_arch="x86_64") { "x64" } else { "arm64" },
            "cpu":cpu.name, "backend":job.backend(), "device":job.device().map(|d| &d.name),
            "mode":if flag("--cpu") { "cpu" } else { "app" }
        }),
        timings: Timings {
            first: &timings[0],
            repeats: &timings[1..],
        },
    };
    let json = if meeting {
        serde_json::to_string_pretty(&report)?
    } else {
        serde_json::to_string_pretty(&dictation_report(&report, warm, &text, reference.as_ref()))?
    };
    if let Some(path) = value("--output=") {
        fs::write(path, json)?;
    } else {
        println!("{json}");
    }
    Ok(())
}
