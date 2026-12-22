use super::*;
use crate::{
    Channel::{Mic, System},
    SAMPLE_RATE, encode, render_audio,
};
use std::{
    collections::HashMap,
    f32::consts::TAU,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn track(channel: Channel, start: f64, samples: usize, n: usize) -> Track {
    Track {
        channel,
        start,
        samples,
        name: format!("{}-{n:06}.flac", channel.name()),
    }
}

// The same decoder and callback as the hardware driver. Tests explicitly
// request frames, so the clock can be checked without a sound card.
fn synthetic(shared: &Arc<Shared>, source: &mut Source) -> Result<()> {
    pump(shared, source, SAMPLE_RATE)
}

fn wait_for(player: &Player, predicate: impl Fn(&Transport) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !predicate(&player.shared.lock()) {
        assert!(Instant::now() < deadline, "timed out: {:?}", player.state());
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn arbitrary_seeks_match_the_archive_mixer_including_gaps_and_saturation_order() {
    let tracks = vec![
        track(Mic, 2.0, 100, 1),
        track(System, 0.0, 160, 0),
        track(Mic, 10.0, 24, 2),
        track(Mic, 1.0, 115, 0),
        track(System, 22.0, 200, 1),
        track(Mic, 40.0, 100, 3),
    ];
    let levels = [30000, 30000, 4000, -20000, i16::MIN, 1];
    let files: HashMap<_, _> = tracks
        .iter()
        .zip(levels)
        .map(|(track, value)| {
            (
                track.name.clone(),
                encode(&vec![value; track.samples]).unwrap(),
            )
        })
        .collect();
    let cache = files.clone();
    let mut source = Source::new(
        tracks.clone(),
        800,
        Box::new(move |name| Ok(cache[name].clone())),
    )
    .unwrap();
    for channel in [None, Some(Mic), Some(System)] {
        for range in [300..700, 0..68, 0..800, 28..256, 200..221, 80..610] {
            let expected = render_audio(&tracks, range.clone(), channel, |name| {
                Ok(files[name].clone())
            })
            .unwrap();
            let mut out = vec![0; range.len()];
            source.read(channel, range.start, &mut out).unwrap();
            assert_eq!(out, expected);
        }
    }
}

#[test]
fn tempo_preserves_pitch_and_duration_across_all_speeds_and_resampling() {
    let n = SAMPLE_RATE + 7;
    let pcm: Vec<_> = (0..n)
        .map(|i| (220.0 * TAU * i as f32 / SAMPLE_RATE as f32).sin())
        .map(|s| (s * 18000.0) as i16)
        .collect();
    let file = encode(&pcm).unwrap();
    let mut input = Source::new(
        vec![track(Mic, 0.0, n, 0)],
        n,
        Box::new(move |_| Ok(file.clone())),
    )
    .unwrap();
    for hz in [16000, 44100, 48000] {
        for rate in RATES {
            let mut r = Renderer::new(0, n, None, rate, hz);
            let mut samples = Vec::new();
            let mut part = Vec::new();
            while !r.finished() {
                r.render(&mut input, &mut part).unwrap();
                samples.extend_from_slice(&part);
            }
            assert_eq!(
                samples.len(),
                (n as f64 * hz as f64 / (rate * SAMPLE_RATE as f64)).ceil() as usize
            );
            if rate == 1.0 && hz == SAMPLE_RATE {
                assert!(
                    samples
                        .iter()
                        .zip(&pcm)
                        .all(|(&x, &y)| x * 32768.0 == f32::from(y))
                );
            }
            let signal = &samples[hz / 12..samples.len() - hz / 12];
            let crossings = signal
                .windows(2)
                .filter(|v| v[0] <= 0.0 && v[1] > 0.0)
                .count();
            let frequency = crossings as f64 * hz as f64 / signal.len() as f64;
            assert!(
                (frequency - 220.0).abs() < 3.0,
                "{hz} Hz, {rate}x, pitch {frequency}"
            );
        }
    }
}

#[test]
fn stale_read_does_not_replace_a_new_seek_track_or_speed() {
    let n = 16000;
    let tracks = vec![track(Mic, 0.0, n, 0), track(System, 0.0, n, 0)];
    let system = encode(&vec![6000; n]).unwrap();
    let (begin, started) = mpsc::channel();
    let (resume, next) = mpsc::channel();
    let mut player = Player::new(tracks, 1000.0, -30.0, move |name| {
        if name.starts_with("mic") {
            begin.send(()).unwrap();
            next.recv_timeout(Duration::from_secs(3)).unwrap();
            return Err(Error::Damaged);
        }
        Ok(system.clone())
    })
    .unwrap();
    player.driver = synthetic;
    assert_eq!(player.state().position, 0.0);
    player.play();
    started.recv_timeout(Duration::from_secs(3)).unwrap();
    let mut out = [100i16; 320];
    device::write(&player.shared, 2, SAMPLE_RATE, &mut out, Duration::ZERO);
    assert_eq!(out, [0; 320]);
    assert_eq!(player.state().position, 0.0);
    player.seek(500.0);
    player.select(Some(System));
    player.set_rate(1.5);
    player.set_rate(0.0);
    assert_eq!(player.state().position, 500.0);
    assert!(player.state().playing);
    resume.send(()).unwrap();
    wait_for(&player, |t| t.queue.len() >= 3200);
    device::write(&player.shared, 2, SAMPLE_RATE, &mut out, Duration::ZERO);
    assert_eq!(out, [6000; 320]);
    assert_eq!(
        player.state(),
        State {
            position: 515.0,
            duration: 1000.0,
            rate: 1.5,
            channel: Some(System),
            playing: true,
            error: None,
        }
    );
    player.pause();
    device::write(&player.shared, 2, SAMPLE_RATE, &mut out, Duration::ZERO);
    assert_eq!(out, [0; 320]);
    assert_eq!(player.state().position, 515.0);
    player.seek(5000.0);
    assert_eq!(player.state().position, 1000.0);
    player.toggle();
    assert_eq!(player.state().position, 0.0);
    player.toggle();
    assert!(!player.state().playing);
}

#[test]
fn bad_chunk_can_be_retried_and_end_of_audio_does_not_advance_through_padding() {
    let count = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&count);
    let mut player = Player::new(vec![track(Mic, 0.0, 360, 0)], 22.5, 5.0, move |_| {
        if calls.fetch_add(1, Ordering::Relaxed) == 0 {
            Ok(vec![0; 20])
        } else {
            encode(&[999; 360])
        }
    })
    .unwrap();
    player.driver = synthetic;
    player.select(Some(System));
    assert_eq!(player.state().channel, None);
    assert_eq!(count.load(Ordering::Relaxed), 0);
    player.toggle();
    wait_for(&player, |t| t.state.error.is_some());
    assert!(!player.state().playing);
    player.play();
    wait_for(&player, |t| t.eof);
    let mut mono = [0i16; 320];
    device::write(
        &player.shared,
        1,
        SAMPLE_RATE,
        &mut mono,
        Duration::from_millis(30),
    );
    assert_eq!(player.shared.lock().drain, Duration::from_micros(47_500));
    assert_eq!(&mono[..280], &[999; 280]);
    assert_eq!(&mono[280..], &[0; 40]);
    assert_eq!(player.state().position, 22.5);
    assert!(!player.state().playing);
    assert_eq!(player.state().error, None);
    assert_eq!(count.load(Ordering::Relaxed), 2);
}
