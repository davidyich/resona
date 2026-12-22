use super::*;
use std::io::Cursor;

#[test]
fn disconnected_reply_replays_once_and_native_failure_keeps_its_status() {
    let cancel = AtomicBool::new(false);
    let mut attempts = Vec::new();
    let result = replay_lost(&cancel, |restart| {
        attempts.push(restart);
        if !restart {
            return status(&mut Cursor::new(b"{\"Ok\":nu"));
        }
        let mut reply = Vec::new();
        let _ = acknowledge::<()>(&mut reply, Err(SpeechError::Native(23)));
        status(&mut Cursor::new(reply))
    });
    assert_eq!(attempts, [false, true]);
    assert!(matches!(result, Err(SpeechError::Native(23))));

    let mut attempts = 0;
    let result = replay_lost(&cancel, |_| {
        attempts += 1;
        let mut reply = Vec::new();
        let _ = acknowledge::<()>(&mut reply, Err(SpeechError::Path));
        status(&mut Cursor::new(reply))
    });
    assert_eq!(attempts, 1);
    assert!(matches!(result, Err(SpeechError::Activity(message)) if message.contains("path")));
}

#[test]
fn repeat_disconnect_fails_and_abort_does_not_open_another_process() {
    let cancel = AtomicBool::new(false);
    let mut attempts = 0;
    let result: Result<()> = replay_lost(&cancel, |_| {
        attempts += 1;
        Err(SpeechError::ProcessLost)
    });
    assert!(matches!(result, Err(SpeechError::ProcessLost)));
    assert_eq!(attempts, 2);
    let result: Result<()> = replay_lost(&cancel, |retry| {
        assert!(!retry);
        cancel.store(true, Ordering::Relaxed);
        Err(SpeechError::ProcessLost)
    });
    assert!(matches!(result, Err(SpeechError::Canceled)));
}

const STALL: &str = "RESONA_ACTIVITY_STALLED_FIXTURE";

#[test]
fn stalled_fixture() {
    if std::env::var_os(STALL).is_some() {
        thread::sleep(Duration::from_secs(8));
    }
}

#[test]
fn cancellation_releases_blocked_pcm_write_and_reaps_only_its_worker() {
    let child = command(&std::env::current_exe().unwrap())
        .args(["--exact", "speech::worker::tests::stalled_fixture"])
        .env(STALL, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = Pipe::open(child).unwrap();
    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(70));
            cancel.store(true, Ordering::Relaxed);
        });
        pipe.exchange(&cancel, |input, _| {
            input
                .write_all(&vec![0; 4 * 1024 * 1024])
                .map_err(|_| SpeechError::ProcessLost)
        })
    });
    assert!(matches!(result, Err(SpeechError::Canceled)));
    assert!(!pipe.child.wait().unwrap().success());
    assert!(start.elapsed() < Duration::from_secs(3));
}

const CRASH_FIXTURE: &str = "RESONA_TEST_ACTIVITY_TRUNCATE";
const READY: &str = "resona-test-activity-ready";

fn fixture_pcm(system: bool) -> Vec<i16> {
    let stride = if system { 73 } else { 41 };
    (0..2 * SAMPLE_RATE)
        .map(|n| (n * stride % 65_536) as i16)
        .collect()
}

fn fixture_pipe() -> Result<Pipe> {
    let child = command(&std::env::current_exe()?)
        .args([
            "--exact",
            "speech::worker::tests::truncated_worker_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env(CRASH_FIXTURE, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut pipe = Pipe::open(child)?;
    // The Rust test harness writes a banner before entering the fixture.
    let mut line = String::new();
    loop {
        line.clear();
        if pipe.output.read_line(&mut line)? == 0 {
            return Err(SpeechError::ProcessLost);
        }
        if line.trim() == READY {
            return Ok(pipe);
        }
    }
}

#[test]
#[ignore = "child process for truncated_worker_restores_both_tracks"]
fn truncated_worker_fixture() -> Result<()> {
    use crate::speech::{activity::Diarizer, samples_from_pcm};

    if std::env::var_os(CRASH_FIXTURE).is_none() {
        return Ok(());
    }
    struct OneSpeaker;
    impl Diarizer for OneSpeaker {
        fn accelerated(&self) -> bool {
            false
        }
        fn turns(&mut self, pcm: &[f32]) -> Result<Vec<(std::ops::Range<usize>, i32)>> {
            Ok(vec![(0..pcm.len(), 3)])
        }
    }

    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    writeln!(output, "\n{READY}")?;
    output.flush()?;
    let (setup, mut speakers, cpu): (Setup, Speakers, bool) = receive(&mut input)?;
    if setup.sortformer.is_some() {
        assert!(setup.silero.is_none() && !cpu);
        acknowledge(&mut output, Ok(()))?;
        if setup.bundle.ends_with("unavailable") {
            let _ = acknowledge::<()>(&mut output, Err(SpeechError::Native(11)));
            return Ok(());
        }
        acknowledge(&mut output, Ok(()))?;
        for first in [0, SAMPLE_RATE / 2] {
            let (len, offset, end, work): (usize, usize, usize, Work) = receive(&mut input)?;
            assert_eq!(
                (len, offset, end),
                (SAMPLE_RATE, first, first + SAMPLE_RATE)
            );
            let Work::Separate(voice) = work else {
                panic!("expected VAD regions");
            };
            assert_eq!(voice, [Region::new(first + 1500, end - 1200)]);
            let mut pcm = vec![0f32; len];
            input.read_exact(bytemuck::cast_slice_mut(&mut pcm))?;
            assert!(pcm == samples_from_pcm(&fixture_pcm(true)[first..end]));
            if setup.bundle.ends_with("native-error") {
                let _ = acknowledge::<()>(&mut output, Err(SpeechError::Native(23)));
                return Ok(());
            }
            acknowledge(&mut output, Ok(()))?;
            if setup.backend == Backend::Cuda {
                output.write_all(b"[{\"voice\":[")?;
                output.flush()?;
                std::process::exit(86);
            }
            assert_eq!(setup.backend, Backend::Vulkan);
            let result = Detection {
                voice,
                core_end: end,
                vad_ms: 0.,
                separation_ms: 3.,
                separation_backend: Some(setup.backend),
            };
            send(&mut output, &(result, Some(&speakers)))?;
        }
        return Ok(());
    }
    assert!(setup.bundle.ends_with("Встреча №1"));
    acknowledge(&mut output, Ok(()))?;
    acknowledge(&mut output, Ok(()))?;

    // The replacement must start with the lost system window, not the
    // preceding microphone window, and receive the entire PCM overlap again.
    for index in (if cpu { 3 } else { 0 })..6 {
        let (len, first, target, system): (usize, usize, usize, bool) = receive(&mut input)?;
        assert_eq!(
            (len, first, target, system),
            (
                SAMPLE_RATE,
                index / 2 * (SAMPLE_RATE / 2),
                first + SAMPLE_RATE,
                index % 2 == 1
            )
        );
        let mut pcm = vec![0f32; len];
        input.read_exact(bytemuck::cast_slice_mut(&mut pcm))?;
        assert!(pcm == samples_from_pcm(&fixture_pcm(system)[first..target]));
        let mut voice = detect(None, &pcm, first)?;
        let core_end = boundary(&voice, first, target, &pcm);
        if system {
            voice = speakers.separate(
                &mut Some(OneSpeaker),
                &pcm,
                first,
                &voice,
                core_end,
                || unreachable!(),
            )?;
        }
        let reply = (
            Detection {
                voice,
                core_end,
                vad_ms: 0.,
                separation_ms: 0.,
                separation_backend: system.then_some(if cpu {
                    Backend::Cpu
                } else {
                    Backend::Vulkan
                }),
            },
            system.then_some(&speakers),
        );
        acknowledge(&mut output, Ok(()))?;
        if !cpu && index == 3 {
            // Success status is already on the pipe. Die before the new
            // speaker checkpoint has been completely transferred.
            let bytes = serde_json::to_vec(&reply).unwrap();
            output.write_all(&bytes[..bytes.len() - 4])?;
            output.flush()?;
            std::process::exit(86);
        }
        send(&mut output, &reply)?;
    }
    Ok(())
}

#[test]
fn cuda_speaker_process_replays_exact_voice_pcm_and_stays_on_bundled_provider() -> Result<()> {
    let cancel = AtomicBool::new(false);
    for mode in ["unavailable", "disconnected", "native-error"] {
        let mut launches = 0;
        let mut remote = Remote::new(
            Setup {
                bundle: mode.into(),
                silero: None,
                sortformer: Some("fixture.gguf".into()),
                backend: Backend::Cuda,
            },
            Some("standard".into()),
        );
        for first in [0, SAMPLE_RATE / 2] {
            let end = first + SAMPLE_RATE;
            let voice = vec![Region::new(first + 1500, end - 1200)];
            let samples = crate::speech::samples_from_pcm(&fixture_pcm(true)[first..end]);
            let result = remote.analyze(
                &samples,
                first,
                end,
                Work::Separate(voice.clone()),
                &cancel,
                || {
                    launches += 1;
                    fixture_pipe()
                },
            );
            if mode == "native-error" {
                assert!(matches!(result, Err(SpeechError::Native(23))));
                assert_eq!(launches, 1);
                break;
            }
            let detected = result?;
            assert_eq!(launches, 2);
            assert_eq!(detected.voice, voice);
            assert_eq!(detected.separation_backend, Some(Backend::Vulkan));
            assert_eq!(remote.setup.bundle, PathBuf::from("standard"));
        }
    }
    Ok(())
}

#[test]
fn explicit_diarization_backend_only_overrides_windows_speaker_selection() {
    assert_eq!(speaker_backend(true, true, None), Backend::Cuda);
    assert_eq!(speaker_backend(true, false, Some("cuda")), Backend::Vulkan);
    assert_eq!(speaker_backend(true, true, Some("vulkan")), Backend::Vulkan);
    assert_eq!(speaker_backend(true, true, Some("cpu")), Backend::Cpu);
    assert_eq!(speaker_backend(false, true, None), Backend::Cpu);
}

#[test]
fn truncated_worker_restores_both_tracks_and_last_speaker_checkpoint() -> Result<()> {
    use crate::{Channel, Track, decode, encode, render_audio, speech::samples_from_pcm};
    use std::fs;

    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("Встреча №1");
    fs::create_dir(&dir)?;
    let tracks = [Channel::Mic, Channel::System].map(|channel| Track {
        name: format!("{}-000001.flac", channel.name()),
        channel,
        samples: SAMPLE_RATE * 2,
        start: 0.,
    });
    let originals = [fixture_pcm(false), fixture_pcm(true)];
    for (track, pcm) in tracks.iter().zip(&originals) {
        fs::write(dir.join(&track.name), encode(pcm)?)?;
    }
    let mut remote = Remote {
        setup: Setup {
            bundle: dir.clone(),
            silero: None,
            sortformer: None,
            backend: Backend::Vulkan,
        },
        worker: None,
        previous: Speakers::default(),
        cpu: false,
        fallback: None,
    };
    let cancel = AtomicBool::new(false);
    let mut restored = [Vec::<i16>::new(), Vec::new()];
    let mut launches = 0;
    for first in [0, SAMPLE_RATE / 2, SAMPLE_RATE] {
        let end = first + SAMPLE_RATE;
        for (index, track) in tracks.iter().enumerate() {
            let pcm = render_audio(&tracks, first..end, Some(track.channel), |name| {
                Ok(fs::read(dir.join(name))?)
            })?;
            let system = track.channel == Channel::System;
            let detection = remote.analyze(
                &samples_from_pcm(&pcm),
                first,
                end,
                Work::Analyze(system),
                &cancel,
                || {
                    launches += 1;
                    fixture_pipe()
                },
            )?;
            assert_eq!(remote.cpu, first == SAMPLE_RATE || (first > 0 && system));
            assert_eq!(detection.core_end, end);
            assert_eq!(
                detection.voice,
                [Region {
                    first,
                    end,
                    speaker: system.then_some(3),
                    continues: system && first > 0,
                }]
            );
            let through = restored[index].len();
            restored[index].extend_from_slice(&pcm[through - first..detection.core_end - first]);
        }
    }
    assert_eq!(launches, 2);
    drop(remote);
    assert!(restored == originals);
    for (track, source) in tracks.iter().zip(&originals) {
        let bytes = fs::read(dir.join(&track.name))?;
        assert!(decode(&bytes, track.samples)? == *source);
    }
    Ok(())
}
