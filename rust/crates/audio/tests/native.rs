use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use resona_audio::{
    pcm_from_le,
    speech::{
        Backend, decode_window,
        native::{Role, Runtime},
        samples_from_pcm,
    },
};
use std::{io::Read, path::Path};

#[test]
#[ignore = "requires the speech directory of a packaged desktop build"]
fn packaged_runtime_loads_and_validates_the_native_abi() -> Result<(), Box<dyn std::error::Error>> {
    let speech = std::env::var_os("RESONA_PACKAGED_SPEECH")
        .ok_or("Set RESONA_PACKAGED_SPEECH to the unpacked speech directory")?;
    let _runtime = Runtime::verified(Path::new(&speech))?;
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "isolated GigaAM v4 + Silero and the Windows package, CPU only"]
fn cpu_dictation_keeps_native_times_after_errors_and_at_the_draft_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    use resona_audio::{
        Channel, Error, Kind, Track, encode,
        speech::{DictationPass, ModelId, ModelStore, Recognizer, Recording, Segment, SpeechError},
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let store = ModelStore::new(root.join(".artifacts/models"));
    let cancel = AtomicBool::new(false);
    for model in [ModelId::Gigaam4, ModelId::Silero] {
        assert!(store.verified(model, &cancel)?.is_some());
    }
    let models = store.models(ModelId::Gigaam4, true, false)?;
    let runtime = Runtime::verified_for(
        &root.join("node_modules/@transcribe-cpp/win32-x64-cpu-vulkan"),
        Kind::Dictation,
        Backend::Cpu,
    )?;
    let voice: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("assets/voice-test.json"))?)?;
    for language in ["ru", "en"] {
        let compressed = STANDARD.decode(voice[language].as_str().unwrap())?;
        let mut raw = vec![];
        GzDecoder::new(&compressed[..]).read_to_end(&mut raw)?;
        let pcm = pcm_from_le(&raw)?;
        let flac = encode(&pcm)?;
        let mut vad = runtime.load(
            models.silero.as_deref().unwrap(),
            Role::Silero,
            Backend::Cpu,
            None,
        )?;
        let mut reference = runtime.load(&models.speech, Role::Speech, Backend::Cpu, None)?;
        reference.language(language)?;
        let mut expected = vec![];
        for region in vad.voice(&samples_from_pcm(&pcm))? {
            let offset = region.start as f64 / 16.;
            for span in decode_window(&mut reference, &pcm[region], false)? {
                expected.push(Segment {
                    text: span.text,
                    start: offset + span.start as f64,
                    end: offset + span.end as f64,
                    channel: Channel::Mic,
                    turn_start: false,
                });
            }
        }
        assert!(!expected.is_empty());
        drop(reference);
        drop(vad);
        let mut engine = Recognizer::new(&runtime, models.clone(), Backend::Cpu, language);
        engine.warm()?;
        assert_eq!(engine.device().unwrap().kind, "cpu");
        let tracks = (0..7)
            .map(|i| Track {
                name: format!("mic-{i:06}.flac"),
                channel: Channel::Mic,
                start: (i * 4000) as f64,
                samples: pcm.len(),
            })
            .collect::<Vec<_>>();
        let short = Recording {
            kind: Kind::Dictation,
            tracks: &tracks[..1],
            duration: pcm.len() as f64 / 16.,
        };
        assert!(matches!(
            engine.recognize(short, |_| Err(Error::Damaged), &cancel, |_| {}),
            Err(SpeechError::Audio(Error::Damaged))
        ));
        let interrupted = engine.recognize(
            short,
            |_| {
                cancel.store(true, Ordering::Relaxed);
                Ok(flac.clone())
            },
            &cancel,
            |_| {},
        );
        assert!(matches!(interrupted, Err(SpeechError::Canceled)));
        cancel.store(false, Ordering::Relaxed);
        let read = |_: &str| Ok(flac.clone());
        let recovered = engine.recognize(short, read, &cancel, |_| {})?;
        assert_eq!(recovered, expected);
        if language == "ru" {
            let long = Recording {
                kind: Kind::Dictation,
                tracks: &tracks,
                duration: 28_000.,
            };
            let full = engine.recognize(long, read, &cancel, |_| {})?;
            // B3's GigaAM v4 can produce empty results on identical clips
            // separated by digital silence. Splitting at the draft checkpoint
            // must still return exactly the transcript of the continuous job.
            let (through, mut prefix) = engine.recognize_pass(
                long,
                DictationPass {
                    through: 0,
                    preparing: true,
                },
                read,
                &cancel,
                |_| {},
            )?;
            assert!(!prefix.is_empty() && through > 0 && through < 28 * 16_000);
            let (end, tail) = engine.recognize_pass(
                long,
                DictationPass {
                    through,
                    preparing: false,
                },
                read,
                &cancel,
                |_| {},
            )?;
            assert_eq!(end, 28 * 16_000);
            prefix.extend(tail);
            assert_eq!(prefix, full);
            // A new mic phrase starts immediately after a saved checkpoint.
            // Its times must use the original recording's coordinates.
            let after = [Track {
                start: 21_000.,
                ..tracks[0].clone()
            }];
            let (end, tail) = engine.recognize_pass(
                Recording {
                    kind: Kind::Dictation,
                    tracks: &after,
                    duration: 21_000. + short.duration,
                },
                DictationPass {
                    through: 21 * 16_000,
                    preparing: false,
                },
                read,
                &cancel,
                |_| {},
            )?;
            assert_eq!(end, 21 * 16_000 + pcm.len());
            for segment in &mut expected {
                segment.start += 21_000.;
                segment.end += 21_000.;
            }
            assert_eq!(tail, expected);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires checked Windows speech runtime; transport is a memory-only fake"]
fn cloud_windows_keep_channels_exact_pcm_and_cancel_without_replay()
-> Result<(), Box<dyn std::error::Error>> {
    use resona_audio::{
        Channel, Kind, Track, encode,
        speech::{CloudDecoder, ModelStore, Recognizer, Recording, Span, SpeechError},
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Mock<'a> {
        calls: usize,
        abort: Option<&'a AtomicBool>,
        fail: bool,
    }
    impl CloudDecoder for Mock<'_> {
        fn transcribe(&mut self, pcm: &[i16]) -> resona_audio::speech::Result<Vec<Span>> {
            let level = if self.calls == 0 { i16::MIN } else { i16::MAX };
            assert_eq!(pcm, &[level; 1600]);
            self.calls += 1;
            if self.fail {
                return Err(SpeechError::Cloud("HTTP 400".into()));
            }
            if let Some(flag) = self.abort {
                flag.store(true, Ordering::Release);
            }
            Ok(vec![Span {
                start: 0,
                end: 100,
                text: format!("part {}", self.calls),
            }])
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let runtime =
        Runtime::verified(&root.join("node_modules/@transcribe-cpp/win32-x64-cpu-vulkan"))?;
    let store = ModelStore::new(root.join(".artifacts/models"));
    let tracks =
        [(Channel::System, "system"), (Channel::Mic, "mic")].map(|(channel, prefix)| Track {
            channel,
            start: 0.,
            samples: 1600,
            name: format!("{prefix}-000000.flac"),
        });
    let run = |mock: &mut Mock<'_>, cancel: &AtomicBool| {
        let mut engine = Recognizer::cloud(&runtime, &store, false, false, mock)?;
        engine.recognize(
            Recording {
                kind: Kind::Meeting,
                duration: 100.,
                tracks: &tracks,
            },
            |name| {
                encode(
                    &[if name.starts_with("system") {
                        i16::MIN
                    } else {
                        i16::MAX
                    }; 1600],
                )
            },
            cancel,
            |_| {},
        )
    };
    let flag = AtomicBool::new(false);
    let mut mock = Mock {
        calls: 0,
        abort: None,
        fail: false,
    };
    let results = run(&mut mock, &flag)?;
    assert_eq!(mock.calls, 2);
    assert_eq!(
        results
            .iter()
            .map(|s| (s.channel, s.start, s.end, s.text.as_str()))
            .collect::<Vec<_>>(),
        [
            (Channel::System, 0., 100., "part 1"),
            (Channel::Mic, 0., 100., "part 2")
        ]
    );
    mock.calls = 0;
    mock.fail = true;
    assert!(matches!(run(&mut mock, &flag), Err(SpeechError::Cloud(_))));
    assert_eq!(mock.calls, 1);
    mock.calls = 0;
    mock.fail = false;
    mock.abort = Some(&flag);
    assert!(matches!(run(&mut mock, &flag), Err(SpeechError::Canceled)));
    assert_eq!(mock.calls, 1);
    Ok(())
}

#[test]
#[ignore = "requires isolated .artifacts/models and bundled Windows CUDA runtime"]
fn native_sessions_transcribe_the_bundled_synthetic_phrase()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let models = root.join(".artifacts/models");
    let runtime = Runtime::verified(&models.join("cuda-0.6.0-12.8.1"))?;
    eprintln!("{:?}", runtime.devices()?);
    let voice: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("assets/voice-test.json"))?)?;
    let compressed = STANDARD.decode(voice["ru"].as_str().unwrap())?;
    let mut raw = vec![];
    GzDecoder::new(&compressed[..]).read_to_end(&mut raw)?;
    let pcm = pcm_from_le(&raw)?;
    let samples = samples_from_pcm(&pcm);
    let mut vad = runtime.load(
        &models.join("silero-vad-v6.2-F32.gguf"),
        Role::Silero,
        Backend::Cpu,
        None,
    )?;
    let speech = vad.voice(&samples)?;
    eprintln!("Speech: {speech:?}");
    assert!(!speech.is_empty());
    let mut diar = runtime.load(
        &models.join("diar_streaming_sortformer_4spk-v2.1-Q8_0.gguf"),
        Role::Sortformer,
        Backend::Vulkan,
        None,
    )?;
    let turns = diar.turns(&samples)?;
    eprintln!("Turns: {turns:?}");
    assert!(!turns.is_empty());
    let mut asr = runtime.load(
        &models.join("gigaam-v4-e2e-rnnt-Q8_0.gguf"),
        Role::Speech,
        Backend::Cuda,
        None,
    )?;
    asr.language("ru")?;
    let spans = decode_window(&mut asr, &pcm, true)?;
    eprintln!("Transcript: {spans:?}");
    assert!(spans.iter().any(|s| s.text.to_lowercase().contains("утр")));
    Ok(())
}
