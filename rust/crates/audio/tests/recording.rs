use resona_audio::{
    BLOCK,
    Channel::{Mic, System},
    Error, Kind, MicrophoneWindow, Recorder, Timeline, Track,
    capture::{Input, Packet},
    decode, encode, peak, render_audio, wav_header, wav_range,
};
use std::{collections::HashMap, sync::atomic::AtomicBool};

#[test]
fn beta16_encoder_output_and_unspecified_flac_sample_count() {
    use sha2::{Digest, Sha256};
    let pcm: Vec<i16> = (0..16000).map(|i| (i * 37) as i16).collect();
    let mut flac = encode(&pcm).unwrap();
    // Independent fixture hash from the Test 0.1.22-beta.16 resona_encode ABI.
    assert_eq!(
        format!("{:x}", Sha256::digest(&flac)),
        "a4512bb50262eae337c000b0eca11102b4b2506b3b623ba366759222df0cacdc"
    );
    // STREAMINFO permits a zero total sample count. Decode to EOF and compare
    // against the manifest rather than trusting the header.
    flac[21] &= 0xf0;
    flac[22..26].fill(0);
    assert_eq!(decode(&flac, pcm.len()).unwrap(), pcm);
    assert!(decode(&flac, pcm.len() + 1).is_err());
}

#[test]
fn storage_boundary_uses_exact_flac_and_manifest_names() {
    // The library performs the encryption. Exercise the exact plaintext
    // buffers and the authenticated file names on either side of that boundary.
    let mut timeline = Timeline::default();
    let mut pulse = vec![0; 1600];
    pulse[0] = 10500;
    let mut chunks = timeline.add(System, 0.0, &pulse).unwrap();
    chunks.extend(timeline.add(Mic, 55.0, &pulse).unwrap());
    chunks.extend(timeline.add(System, 250.0, &pulse).unwrap());
    chunks.extend(timeline.finish());
    let mut stored = HashMap::new();
    let tracks: Vec<_> = chunks
        .into_iter()
        .map(|chunk| {
            chunk
                .save(|track, flac| {
                    assert!(flac.starts_with(b"fLaC"));
                    stored.insert(track.name.clone(), flac.to_owned());
                    Ok(())
                })
                .unwrap()
        })
        .collect();
    assert_eq!(timeline.duration(), 350.0);
    assert_eq!(tracks[0].name, "system-000000.flac");
    assert_eq!(tracks[1].name, "mic-000000.flac");
    assert_eq!(tracks[2].name, "system-000001.flac");
    let load = |name: &str| Ok(stored[name].clone());
    let mixed = render_audio(&tracks, 0..16000, None, load).unwrap();
    assert_eq!(
        [0, 55, 100, 250].map(|i| mixed[i * 16]),
        [10500, 10500, 0, 10500]
    );
    let range = wav_range(&tracks, 16000, 1804..1812, Some(Mic), load).unwrap();
    assert_eq!(i16::from_le_bytes([range[0], range[1]]), 10500);
    let mut broken = stored["mic-000000.flac"].clone();
    assert!(decode(&broken, 1599).is_err());
    *broken.last_mut().unwrap() ^= 1;
    assert!(decode(&broken, 1600).is_err());
    let mut invalid = tracks[0].clone();
    invalid.name = "../system-000000.flac".into();
    assert!(render_audio(&[invalid], 0..16, None, |_| unreachable!()).is_err());
}

#[test]
fn long_dictation_preserves_odd_byte_seeks_and_both_chunk_boundaries() {
    let source: Vec<i16> = (0..65 * 16000i32).map(|i| (i * 37) as i16).collect();
    let mut timeline = Timeline::default();
    let mut chunks = timeline.add(Mic, 0.0, &source).unwrap();
    chunks.extend(timeline.finish());
    let mut files = HashMap::new();
    let tracks: Vec<Track> = chunks
        .into_iter()
        .map(|chunk| {
            files.insert(chunk.track.name.clone(), encode(&chunk.pcm).unwrap());
            chunk.track
        })
        .collect();
    assert_eq!(
        tracks.iter().map(|t| t.samples).collect::<Vec<_>>(),
        [BLOCK, BLOCK, 80000]
    );
    let mut expected = wav_header(source.len()).unwrap().to_vec();
    expected.extend(source.iter().flat_map(|x| x.to_le_bytes()));
    for range in [
        0..expected.len(),
        5..41,
        38..51,
        960041..960049,
        1920042..1920048,
        2048044..expected.len(),
    ] {
        let actual = wav_range(&tracks, source.len(), range.clone(), Some(Mic), |name| {
            Ok(files[name].clone())
        })
        .unwrap();
        assert_eq!(actual, expected[range]);
    }
}

#[test]
fn simultaneous_channels_saturate_and_do_not_wrap() {
    let mut t = Timeline::default();
    let pcm = [-32768, 32767, 4000];
    for channel in [Mic, System] {
        t.add(channel, 0.0, &pcm).unwrap();
    }
    let tracks: Vec<_> = t.finish().into_iter().map(|c| c.track).collect();
    let mixed = render_audio(&tracks, 0..4, None, |_| encode(&pcm)).unwrap();
    assert_eq!(mixed, [-32768, 32767, 8000, 0]);
    assert_eq!(peak(&mixed), 32768);
}

#[test]
fn pauses_trim_buffered_packets_and_interrupted_source_keeps_available_audio() {
    let mut recorder = Recorder::new(Kind::Meeting, true);
    recorder.push(System, 0.0, &[24; 320]).unwrap();
    recorder.toggle_pause(20.0);
    recorder.push(System, 22.0, &[99; 320]).unwrap();
    recorder.toggle_pause(120.0);
    recorder.push(System, 110.0, &[48; 320]).unwrap();
    let end = recorder.finish(true);
    assert!(matches!(end.status, Err(Error::MissingTracks)));
    assert_eq!(end.duration, 30.0);
    assert_eq!(end.chunks[0].pcm, [&[24; 320][..], &[48; 160][..]].concat());
    let mut interrupted = Recorder::new(Kind::Note, true);
    interrupted.push(Mic, 0.0, &[1; 320]).unwrap();
    let end = interrupted.finish(false);
    assert!(matches!(end.status, Err(Error::Interrupted)));
    assert_eq!(end.chunks[0].track.samples, 320);
}

#[test]
fn delayed_dictation_does_not_consume_meeting_audio_before_or_after_keypress() {
    let mut clip = MicrophoneWindow::new(1025.0);
    let all: Vec<_> = (0..1600i16).collect();
    let mut offsets = vec![];
    let mut audio = vec![];
    for ms in [0, 20, 40, 60, 80] {
        if ms == 40 {
            clip.stop(42.5);
        }
        if let Some((at, pcm)) = clip.push(1000.0 + ms as f64, &all[ms * 16..(ms + 20) * 16]) {
            offsets.push(at);
            audio.extend_from_slice(pcm);
        }
    }
    assert_eq!(audio, all[400..1080]);
    assert_eq!(offsets, [0.0, 15.0, 35.0]);
    assert!(clip.closed(1080.0));
    let mut lost = MicrophoneWindow::new(300.0);
    lost.stop(100.0);
    lost.stop(1000.0);
    assert!(!lost.closed(579.9));
    assert!(lost.closed(580.0));
    assert!(lost.push(300.0, &[1]).is_none());
}

#[test]
fn reminders_ignore_noise_and_rearm_after_confirmation() {
    let mut recorder = Recorder::new(Kind::Meeting, true);
    recorder.tick(295000.0, 5);
    recorder.push(Mic, 295000.0, &[257; 3200]).unwrap();
    assert_eq!(recorder.tick(299999.0, 5).quiet, None);
    assert_eq!(recorder.tick(300000.0, 5).quiet, Some(5));
    recorder.tick(700000.0, 5);
    recorder.keep();
    recorder.tick(800000.0, 5);
    recorder
        .push(Mic, 800000.0, &phrase("ru")[..16000])
        .unwrap();
    assert_eq!(recorder.tick(1000001.0, 5).quiet, None);
    assert_eq!(recorder.tick(1101000.0, 5).quiet, Some(5));
}

#[test]
fn all_meeting_reminders_keep_recording_until_a_response() {
    for minutes in [2, 5, 10, 15] {
        let period = f64::from(minutes) * 60_000.;
        let signal = period - 1000.;
        for channel in [Mic, System] {
            let mut recorder = Recorder::new(Kind::Meeting, true);
            assert_eq!(recorder.tick(signal, minutes).quiet, None);
            recorder
                .push(channel, signal, &phrase("ru")[..16000])
                .unwrap();
            let tick = recorder.tick(period, minutes);
            let levels = |state: &resona_audio::CaptureState| match channel {
                Mic => (state.mic, state.system),
                System => (state.system, state.mic),
            };
            assert_eq!(tick.quiet, None);
            assert_eq!(levels(&tick), (1., 0.));
            let due = signal + 1000. + period;
            let before = recorder.tick(signal + period - 1., minutes);
            assert_eq!(levels(&before), (0.55, 0.));
            assert_eq!(before.quiet, None);
            assert_eq!(recorder.tick(due, minutes).quiet, Some(minutes));

            // Both tracks still reach storage while the prompt is unanswered.
            let mut chunks = Vec::new();
            for input in [Mic, System] {
                chunks.extend(recorder.push(input, due, &[4000; 1600]).unwrap());
            }
            let confirmed = due + period;
            assert_eq!(recorder.tick(confirmed, minutes).quiet, Some(minutes));
            recorder.keep();
            assert_eq!(recorder.tick(confirmed + period - 1., minutes).quiet, None);
            assert_eq!(
                recorder.tick(confirmed + period, minutes).quiet,
                Some(minutes)
            );
            let done = recorder.finish(true);
            done.status.unwrap();
            assert_eq!(done.duration, due + 100.);
            chunks.extend(done.chunks);
            assert_eq!(chunks.len(), 3);
            for input in [Mic, System] {
                assert!(chunks.iter().any(|chunk| chunk.track.start == due
                    && chunk.track.channel == input
                    && chunk.pcm == [4000; 1600]));
            }
        }
    }

    for (kind, minutes) in [(Kind::Meeting, 0), (Kind::Dictation, 2), (Kind::Note, 2)] {
        let mut recorder = Recorder::new(kind, true);
        assert_eq!(recorder.tick(3_600_000., minutes).quiet, None);
    }
}

#[test]
fn helper_arguments_and_s16le_decoding() {
    let mut input = Input {
        pids: vec![10, 20],
        mic: true,
        mic_id: "External".into(),
    };
    assert_eq!(input.args(true), ["record", "both", "10,20", "External"]);
    input.mic = false;
    input.pids.clear();
    assert_eq!(input.args(true), ["record", "system", "0"]);
    let packet = Packet::decode(Mic, 0.0, "AQD//w==").unwrap();
    assert_eq!(packet.pcm, [1, -1]);
    assert!(Packet::decode(Mic, 0.0, "AQ==").is_err());
}

#[test]
#[ignore = "requires bundled FFmpeg in native/bin"]
fn bundled_ffmpeg_ingests_synthetic_wave_and_allows_cancellation() {
    let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../native/bin")
        .join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.wav");
    let pcm: Vec<i16> = (0..60000).map(|n| n as i16).collect();
    let mut wave = wav_header(pcm.len()).unwrap().to_vec();
    wave.extend(pcm.iter().flat_map(|v| v.to_le_bytes()));
    std::fs::write(&file, wave).unwrap();
    let result =
        resona_audio::import::ingest(&bin, &file, &AtomicBool::new(false), |track, flac| {
            assert_eq!(track.channel, System);
            assert_eq!(decode(flac, track.samples)?, pcm);
            Ok(())
        })
        .unwrap();
    assert_eq!(result.duration, 3750.0);
    assert!(!result.incomplete_audio);
    assert!(matches!(
        resona_audio::import::ingest(&bin, &file, &AtomicBool::new(true), |_, _| unreachable!()),
        Err(Error::Canceled)
    ));
}

fn phrase(locale: &str) -> Vec<i16> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::io::Read;
    let data: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../../assets/voice-test.json")).unwrap();
    let compressed = STANDARD.decode(data[locale].as_str().unwrap()).unwrap();
    let mut pcm = vec![];
    flate2::read::GzDecoder::new(&compressed[..])
        .read_to_end(&mut pcm)
        .unwrap();
    pcm.chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect()
}

#[test]
fn isolated_events_cannot_postpone_the_meeting_prompt() {
    // Reuse a loud fragment of the existing phrase as a short event.
    // Even actual phonation for 100 ms should not buy another five minutes.
    let voice = phrase("ru");
    let mut r = Recorder::new(Kind::Meeting, true);
    for at in [60_000., 120_000., 180_000., 240_000., 299_000.] {
        r.tick(at, 5);
        r.push(Mic, at, &voice[3200..4800]).unwrap();
        r.push(System, at, &voice[3200..4800]).unwrap();
    }
    assert_eq!(r.tick(300_000., 5).quiet, Some(5));
}

#[test]
fn quiet_remote_phrase_without_mic_still_restarts_timer() {
    let mut r = Recorder::new(Kind::Meeting, false);
    let voice = phrase("en").into_iter().map(|x| x / 80).collect::<Vec<_>>();
    for (n, packet) in voice.chunks(160).enumerate() {
        let at = 295_000. + n as f64 * 10.;
        r.tick(at, 5);
        r.push(System, at, packet).unwrap();
    }
    assert_eq!(r.tick(300_000., 5).quiet, None);
}

#[test]
fn reminder_uses_independent_tracks_and_never_changes_pcm() {
    let source = phrase("ru");
    for channel in [Mic, System] {
        for size in [117, 640, 3200, 16000] {
            let mut r = Recorder::new(Kind::Meeting, channel == Mic);
            let mut stored = Vec::new();
            for (i, p) in source.chunks(size).enumerate() {
                let t = 115_000. + (i * size) as f64 / 16.;
                r.tick(t, 2);
                stored.extend(r.push(channel, t, p).unwrap());
            }
            assert_eq!(r.tick(120_000., 2).quiet, None);
            assert_eq!(r.tick(239_000., 2).quiet, Some(2));
            stored.extend(r.finish(true).chunks);
            assert_eq!(
                stored.into_iter().flat_map(|c| c.pcm).collect::<Vec<_>>(),
                source
            );
        }
    }
    let mut r = Recorder::new(Kind::Meeting, false);
    r.push(Mic, 115_000., &source).unwrap();
    assert_eq!(r.tick(120_000., 2).quiet, Some(2));
    assert_eq!(r.tick(120_100., 0).quiet, None);
    r.toggle_pause(120_100.);
    assert_eq!(r.tick(600_000., 2).quiet, None);
    r.toggle_pause(600_000.);
    assert_eq!(r.tick(719_999., 2).quiet, None);
    assert_eq!(r.tick(720_000., 2).quiet, Some(2));
    r.keep();
    assert_eq!(r.tick(839_999., 2).quiet, None);
    assert_eq!(r.tick(840_000., 2).quiet, Some(2));
    assert_eq!(Recorder::new(Kind::Meeting, true).tick(1., 2).quiet, None);
}

#[test]
fn steady_or_intermittent_system_sound_is_not_remote_speech() {
    let mut r = Recorder::new(Kind::Meeting, false);
    // A repeating, constant-level notification sample taken from the fixture.
    let voice = phrase("en");
    for i in 0..50 {
        r.push(System, 117_000. + i as f64 * 40., &voice[1920..2560])
            .unwrap();
    }
    assert_eq!(r.tick(120_000., 2).quiet, Some(2));
}
