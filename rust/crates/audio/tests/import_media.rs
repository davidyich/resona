//! Build fixtures locally with the decoder shipped in the source checkout.
//! Never read system audio devices or pre-existing recordings.
use resona_audio::{Channel, Error, decode, import};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
};

fn ffmpeg() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../native/bin/ffmpeg")
        .with_extension(std::env::consts::EXE_EXTENSION)
}
fn make(path: &Path, args: &[&str]) {
    let output = Command::new(ffmpeg())
        .args(["-nostdin", "-v", "error"])
        .args(args)
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}
fn read(path: &Path) -> (Vec<i16>, import::Imported) {
    let mut pcm = Vec::new();
    let result = import::ingest(&ffmpeg(), path, &AtomicBool::new(false), |track, flac| {
        assert_eq!(track.channel, Channel::System);
        assert_eq!(track.start, pcm.len() as f64 / 16.);
        pcm.extend(decode(flac, track.samples)?);
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(result.duration, pcm.len() as f64 / 16.);
    (pcm, result)
}
fn pitch(pcm: &[i16]) -> usize {
    let samples = &pcm[4000..20_000];
    samples.windows(2).filter(|a| a[0] <= 0 && a[1] > 0).count()
}
const TONE: &str = "sine=frequency=527:duration=2";
const VIDEO: &str = "color=c=red:size=144x90:rate=5:duration=2";

#[test]
#[ignore = "uses the bundled FFmpeg to generate ten local audio/video formats"]
fn media_containers_and_first_audio_track() {
    let temp = tempfile::tempdir().unwrap();
    for (ext, codec) in [
        ("wav", "pcm_s16le"),
        ("WEBM", "opus"),
        ("m4a", "aac"),
        ("aac", "aac"),
        ("flac", "flac"),
        ("aiff", "pcm_s16be"),
        ("ogg", "vorbis"),
        ("opus", "opus"),
    ] {
        let file = temp.path().join(format!("Пример встречи.{ext}"));
        make(
            &file,
            &[
                "-f", "lavfi", "-i", TONE, "-ar", "48000", "-ac", "2", "-c:a", codec, "-strict",
                "-2",
            ],
        );
        let (pcm, result) = read(&file);
        assert!(!result.incomplete_audio, "{ext}");
        assert!(
            (1900.0..2100.0).contains(&result.duration),
            "{ext}: {result:?}"
        );
        assert!(pitch(&pcm).abs_diff(527) < 3, "{ext}: {}", pitch(&pcm));
        eprintln!("{ext}: {:.1} ms, {} Hz", result.duration, pitch(&pcm));
    }
    // The pinned LGPL binary decodes MP3 but does not encode it. A Layer III
    // frame with no main data and zero scalefactors encodes digital silence.
    // 128 kbit/s MPEG-1, 44.1 kHz mono, 1152 samples per frame, no padding.
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0xc0]);
    let mp3 = temp.path().join("silent.mp3");
    fs::write(&mp3, frame.repeat(77)).unwrap();
    let (pcm, result) = read(&mp3);
    assert!(
        !result.incomplete_audio && (2000.0..2020.0).contains(&result.duration),
        "{result:?}"
    );
    assert!(pcm.iter().all(|&s| s == 0));
    eprintln!("mp3: {:.1} ms, 77 silent frames", result.duration);
    let movie = temp.path().join("two-audio-streams.mp4");
    make(
        &movie,
        &[
            "-f",
            "lavfi",
            "-i",
            VIDEO,
            "-f",
            "lavfi",
            "-i",
            TONE,
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=941:duration=2",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map",
            "2:a:0",
            "-disposition:a:0",
            "0",
            "-disposition:a:1",
            "default",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ],
    );
    let (pcm, result) = read(&movie);
    assert!(!result.incomplete_audio && pitch(&pcm).abs_diff(527) < 3);
    eprintln!(
        "MP4 first audio: {} Hz, ignored default track 941 Hz",
        pitch(&pcm)
    );
    let silent = temp.path().join("video-only.mp4");
    make(&silent, &["-f", "lavfi", "-i", VIDEO, "-c:v", "mpeg4"]);
    assert!(
        matches!(import::ingest(&ffmpeg(),&silent,&AtomicBool::new(false),|_,_|unreachable!()),Err(Error::Device(ref e)) if e.contains("no audio track"))
    );
}

#[test]
#[ignore = "uses bundled FFmpeg and the unindexed WebM scenario of tests/imports.test.ts"]
fn unindexed_webm_and_partial_tail() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(ffmpeg())
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=527:duration=7",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "opus",
            "-strict",
            "-2",
            "-b:a",
            "64k",
            "-live",
            "1",
            "-f",
            "webm",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let bytes = output.stdout;
    for (name, size, partial) in [
        ("Пример встречи.WEBM", bytes.len(), false),
        ("partial.webm", bytes.len() * 4 / 5, true),
        ("next.weba", bytes.len(), false),
    ] {
        let file = temp.path().join(name);
        fs::write(&file, &bytes[..size]).unwrap();
        let (pcm, result) = read(&file);
        assert_eq!(result.incomplete_audio, partial);
        assert!(pitch(&pcm).abs_diff(527) < 3);
        if partial {
            assert!((4200.0..6700.0).contains(&result.duration));
        } else {
            assert!((6900.0..7100.0).contains(&result.duration));
        }
        eprintln!("{name}: {:.1} ms, partial={partial}", result.duration);
    }
}
