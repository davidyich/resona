use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use resona_audio::{
    Channel, Kind, Track, encode, pcm_from_le,
    speech::{
        Backend, ModelId, ModelInfo, ModelStore, Recognizer, Recording, SpeechError,
        native::Runtime,
    },
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::atomic::AtomicBool,
};

#[test]
fn language_defaults_keep_explicit_or_working_unavailable_alternatives() {
    use ModelId::*;
    let installed = [ModelInfo {
        id: Whisper,
        installed: true,
        bytes: 1,
        borrowed: false,
        detached: false,
    }];
    assert_eq!(ModelId::recommended(Kind::Note, "auto", "ru"), Gigaam4);
    assert_eq!(ModelId::recommended(Kind::Dictation, "en", "ru"), Parakeet);
    assert_eq!(
        ModelId::recommended(Kind::Meeting, "auto", "en"),
        WhisperTurbo
    );
    assert_eq!(
        Whisper.for_language(Kind::Meeting, false, "ru", "ru", &installed),
        Whisper
    );
    assert_eq!(
        Openai.for_language(Kind::Meeting, false, "ru", "ru", &[]),
        Openai
    );
    assert_eq!(
        Parakeet.for_language(Kind::Dictation, true, "ru", "ru", &[]),
        Parakeet
    );
    assert_eq!(
        WhisperSmall.backend(Kind::Meeting, true, true, None),
        Backend::Auto
    );
    assert_eq!(
        Gigaam4.backend(Kind::Meeting, true, true, None),
        Backend::Cuda
    );
    assert!(!Parakeet.supports(Kind::Meeting));
    assert!(WhisperTurbo.supports(Kind::Note));
    assert_eq!(
        Gigaam4.for_language(Kind::Meeting, true, "zh", "ru", &installed),
        Whisper
    );
    assert_eq!(
        Gigaam4.for_language(Kind::Meeting, true, "es", "ru", &[]),
        WhisperTurbo
    );
}

#[test]
fn language_selection_requires_coverage_of_every_code() {
    use ModelId::*;
    for (codes, ui, dictation, meeting) in [
        ("ru,en", "ru", Gigaam4, Gigaam4),
        ("en,ru", "en", Parakeet, WhisperTurbo),
        ("ru,en,uk", "ru", Parakeet, WhisperTurbo),
        ("es,pt", "ru", CohereNano, WhisperTurbo),
        ("en,es,pt,zh", "ru", CohereNano, WhisperTurbo),
        ("ru,es", "ru", Parakeet, WhisperTurbo),
        ("ru,zh", "ru", WhisperTurbo, WhisperTurbo),
        ("auto", "zh", CohereNano, WhisperTurbo),
    ] {
        for (kind, expected) in [(Kind::Dictation, dictation), (Kind::Meeting, meeting)] {
            let id = ModelId::recommended(kind, codes, ui);
            assert_eq!(id, expected);
            assert!(id.supports(kind) && id.supports_language(codes));
        }
    }
    assert!(Tinyasr.supports_language("ru,en,uk"));
    assert!(!Tinyasr.supports_language("en,pt"));
    assert!(!Parakeet.supports_language("zh"));
    assert!(!Gigaam4.supports_language("ru,uk"));
    assert!(!Openai.supports(Kind::Dictation));
    assert!(!Whisper.supports(Kind::Dictation));
    assert!(Whisper.supports(Kind::Meeting));
    assert_eq!(
        Whisper.for_language(Kind::Dictation, true, "ru", "ru", &[]),
        Gigaam4
    );
    for model in [WhisperSmall, WhisperTurbo] {
        assert!(model.supports(Kind::Dictation));
        assert!(model.supports_language("zh,es,pt,uk"));
        assert!(!model.supports_language("en,"));
    }
}

#[test]
fn borrowed_files_and_detached_markers_survive_restart_without_changing_source() {
    let source = tempfile::tempdir().unwrap();
    let test = tempfile::tempdir().unwrap();
    let spec = ModelId::Silero.spec().unwrap();
    let original = source.path().join(&spec.filename);
    let mut file = File::create(&original).unwrap();
    file.write_all(b"GGUF").unwrap();
    file.set_len(spec.bytes).unwrap();
    drop(file);
    let open = || {
        ModelStore::new(test.path())
            .with_fallback(source.path())
            .unwrap()
    };
    assert!(
        ModelStore::new(source.path())
            .with_fallback(source.path())
            .is_err()
    );
    let store = open();
    assert!(store.list().unwrap()[0].borrowed);
    assert_eq!(
        store.resolve(ModelId::Silero).unwrap().as_ref(),
        Some(&original)
    );
    assert!(
        store
            .verified(ModelId::Silero, &AtomicBool::new(false))
            .unwrap()
            .is_none()
    );
    store.set_detached(ModelId::Silero, true).unwrap();
    assert!(open().list().unwrap()[0].detached);
    assert!(open().resolve(ModelId::Silero).unwrap().is_none());
    assert_eq!(fs::metadata(&original).unwrap().len(), spec.bytes);
    store.set_detached(ModelId::Silero, false).unwrap();
    let local = test.path().join(&spec.filename);
    fs::copy(&original, &local).unwrap();
    assert_eq!(open().resolve(ModelId::Silero).unwrap(), Some(local));
    assert_eq!(fs::read_dir(source.path()).unwrap().count(), 1);
}

#[test]
fn failed_install_leaves_previous_file_and_no_partial_or_replacement() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let target = dir.join(&ModelId::Silero.spec().unwrap().filename);
    fs::write(&target, b"previous").unwrap();
    let store = ModelStore::new(dir);
    let install = |canceled| {
        store.install_from(
            ModelId::Silero,
            &b"bad"[..],
            &AtomicBool::new(canceled),
            |_, _| unreachable!(),
        )
    };
    assert!(matches!(install(false), Err(SpeechError::Checksum)));
    assert!(matches!(install(true), Err(SpeechError::Canceled)));
    let bytes = ModelId::Silero.spec().unwrap().bytes;
    for size in [bytes, bytes + 1] {
        let body = b"GGUF".as_slice().chain(std::io::repeat(0).take(size - 4));
        assert!(matches!(
            store.install_from(ModelId::Silero, body, &AtomicBool::new(false), |p, _| {
                assert!(p < 1., "announced a verified file before validating it");
            }),
            Err(SpeechError::Checksum)
        ));
    }
    assert_eq!(fs::read(&target).unwrap(), b"previous");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
#[ignore = "requires isolated Whisper, Parakeet, Silero and platform bundle"]
fn standard_bundle_recognizes_the_synthetic_phrase_with_each_available_local_model()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let store = ModelStore::new(root.join(".artifacts/models"))
        .with_fallback(Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-models"))?;
    let cancel = AtomicBool::new(false);
    let installed = store.verified_list(&cancel)?;
    let bundle = if cfg!(windows) {
        "win32-x64-cpu-vulkan"
    } else {
        "darwin-arm64-metal"
    };
    let runtime = Runtime::verified(&root.join("node_modules/@transcribe-cpp").join(bundle))?;
    let voice: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("assets/voice-test.json"))?)?;
    let mut raw = vec![];
    GzDecoder::new(&STANDARD.decode(voice["ru"].as_str().unwrap())?[..]).read_to_end(&mut raw)?;
    let pcm = pcm_from_le(&raw)?;
    let flac = encode(&pcm)?;
    let tracks = [Track {
        channel: Channel::Mic,
        start: 0.0,
        samples: pcm.len(),
        name: "mic-000000.flac".into(),
    }];
    for id in [
        ModelId::Whisper,
        ModelId::Parakeet,
        ModelId::Gigaam,
        ModelId::WhisperSmall,
        ModelId::WhisperTurbo,
    ] {
        let present = installed.iter().any(|m| m.id == id && m.installed);
        if !present && !matches!(id, ModelId::Whisper | ModelId::Parakeet) {
            continue;
        }
        assert!(present);
        let kind = if id == ModelId::Parakeet {
            Kind::Dictation
        } else {
            Kind::Meeting
        };
        let entry = Recording {
            kind,
            duration: pcm.len() as f64 / 16.0,
            tracks: &tracks,
        };
        let mut engine = Recognizer::new(
            &runtime,
            store.models(id, true, false)?,
            Backend::Auto,
            "ru",
        );
        assert!(matches!(
            engine.recognize(entry, |_| unreachable!(), &AtomicBool::new(true), |_| {}),
            Err(SpeechError::Canceled)
        ));
        let result = engine.recognize(entry, |_| Ok(flac.clone()), &cancel, |_| {})?;
        eprintln!("{id:?} {:?} {result:?}", engine.backend());
        assert!(result.iter().any(|s| {
            s.channel == Channel::Mic
                && ["утр", "здравств", "добр"]
                    .iter()
                    .any(|p| s.text.to_lowercase().contains(p))
        }));
    }
    let test = tempfile::tempdir()?;
    let destination = ModelStore::new(test.path());
    let silero = store.resolve(ModelId::Silero)?.unwrap();
    destination.install_from(ModelId::Silero, File::open(silero)?, &cancel, |_, _| {})?;
    assert!(destination.verified(ModelId::Silero, &cancel)?.is_some());
    Ok(())
}

#[test]
#[ignore = "requires RESONA_SPEECH_FIXTURES with Whisper Small and FLEURS 16 kHz s16le clips"]
fn whisper_accepts_language_hints_for_dictation_and_meetings()
-> Result<(), Box<dyn std::error::Error>> {
    check_language_clips(ModelId::WhisperSmall, &[Kind::Dictation, Kind::Meeting])
}

#[test]
#[ignore = "requires RESONA_SPEECH_FIXTURES with Cohere Nano and FLEURS 16 kHz s16le clips"]
fn cohere_accepts_language_hints_for_dictation() -> Result<(), Box<dyn std::error::Error>> {
    check_language_clips(ModelId::CohereNano, &[Kind::Dictation])
}

fn check_language_clips(id: ModelId, kinds: &[Kind]) -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::var("RESONA_SPEECH_FIXTURES")?);
    let store = ModelStore::new(&dir);
    let cancel = AtomicBool::new(false);
    assert!(store.verified(id, &cancel)?.is_some());
    let bundle = if cfg!(windows) {
        "win32-x64-cpu-vulkan"
    } else {
        "darwin-arm64-metal"
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let runtime = Runtime::verified_for(
        &root.join("node_modules/@transcribe-cpp").join(bundle),
        Kind::Dictation,
        Backend::Cpu,
    )?;
    // google/fleurs test utterances in the given order, indexed by WAV ID.
    for (code, utterance, words) in [
        ("zh", "10040380210557600780", ["元素", "金属"]),
        ("es", "1008205615316519958", ["gente", "pedro"]),
        ("pt", "10083615766068544069", ["carro", "corrida"]),
        ("uk", "10021730821550109934", ["жін", "заміж"]),
    ] {
        if !id.supports_language(code) {
            continue;
        }
        let pcm = pcm_from_le(&fs::read(dir.join(format!("{code}.pcm")))?)?;
        let flac = encode(&pcm)?;
        let tracks = [Track {
            channel: Channel::Mic,
            start: 0.0,
            samples: pcm.len(),
            name: "mic-000000.flac".into(),
        }];
        let mut engine = Recognizer::new(
            &runtime,
            store.models(id, false, false)?,
            Backend::Cpu,
            code,
        );
        engine.warm()?;
        for &kind in kinds {
            let entry = Recording {
                kind,
                duration: pcm.len() as f64 / 16.,
                tracks: &tracks,
            };
            let result = engine.recognize(entry, |_| Ok(flac.clone()), &cancel, |_| {})?;
            let text = result
                .iter()
                .map(|s| s.text.to_lowercase())
                .collect::<String>();
            eprintln!("{kind:?} {code} {utterance} {text}");
            assert!(
                words.iter().all(|word| text.contains(word)),
                "{kind:?} {code} {utterance} {text}"
            );
        }
    }
    Ok(())
}
