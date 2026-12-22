use super::*;
use resona_library::Entry;
use serde_json::json;

#[test]
fn absolute_local_formats() {
    let base = tempfile::tempdir().unwrap();
    let path = base.path();
    for ext in [
        "wav", "MP3", "WEBM", "weba", "flac", "M4A", "aac", "AIFF", "ogg", "opus", "mov", "mp4",
        "mkv", "mpg",
    ] {
        assert!(local_media(&path.join(format!("задача.{ext}"))));
    }
    for path in [
        "relative.WAV",
        r"\\server\share\sample.wav",
        "//host/share/file.mp4",
        "https://example.test/clip.mp3",
        "file:///tmp/file.wav",
    ] {
        assert!(!local_media(Path::new(path)));
    }
    assert!(!local_media(&path.join("file.wav.exe")));
}

#[test]
fn import_respects_visible_tab_and_enabled_modes() {
    let defaults = json!({});
    let notes = json!({"meetingsEnabled":false});
    let meetings = json!({"voiceNotesEnabled":false});
    let neither = json!({"meetingsEnabled":false,"voiceNotesEnabled":false});
    for tab in [Some(Filter::Meeting), Some(Filter::Summary), None] {
        assert_eq!(file_kind(tab, &defaults), Some(Kind::Meeting));
        assert_eq!(file_kind(tab, &notes), None);
        assert_eq!(file_kind(tab, &neither), None);
    }
    assert_eq!(file_kind(Some(Filter::All), &defaults), Some(Kind::Meeting));
    assert_eq!(file_kind(Some(Filter::All), &notes), Some(Kind::Note));
    assert_eq!(file_kind(Some(Filter::All), &neither), None);
    assert_eq!(file_kind(Some(Filter::Note), &defaults), Some(Kind::Note));
    assert_eq!(file_kind(Some(Filter::Note), &meetings), None);
    assert_eq!(file_kind(Some(Filter::Note), &neither), None);
}

#[test]
fn batch_pins_model_extends_manual_drops_and_keeps_saved_audio_on_abort() {
    let mut q = Queue::default();
    let paths: Vec<_> = ["a.wav", "b.m4a", "invalid.txt"]
        .into_iter()
        .map(PathBuf::from)
        .collect();
    q.append(&paths[..1], Kind::Note, None);
    let s = q.0.as_mut().unwrap();
    s.id = Some("first".into());
    s.finish_one(Ok(false), false);
    s.phase = Phase::Complete;
    q.append(&paths[1..], Kind::Meeting, None);
    let s = q.0.as_mut().unwrap();
    assert_eq!((s.completed, s.total, s.pending.len()), (1, 3, 1));
    s.stopped();
    assert_eq!(s.pending, ["first"]);
    q.append(&paths[..1], Kind::Meeting, Some(ModelId::Gigaam4));
    q.append(&paths[1..], Kind::Meeting, Some(ModelId::Openai));
    let s = q.0.as_mut().unwrap();
    assert_eq!(s.model, Some(ModelId::Gigaam4));
    assert_eq!((s.completed, s.total, s.pending.len()), (0, 3, 0));
    s.remember_audio("second");
    s.phase = Phase::Transcribing;
    assert_eq!(q.request_stop().as_deref(), Some("second"));
    q.append(&paths, Kind::Note, None);
    let s = q.0.as_mut().unwrap();
    assert_eq!(s.total, 3);
    s.stopped();
    assert_eq!(s.pending, ["second"]);
    assert_eq!(s.phase, Phase::Stopped);
}

#[test]
fn retries_exclude_decode_errors_unavailable_audio_and_ready_items() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    let mut ids = Vec::new();
    for status in ["ready", "pending", "failed", "pending"] {
        let mut e = Entry::new("meeting", "imported");
        e.status = status.into();
        let id = e.id.clone();
        lib.put(e)?;
        if ids.len() != 3 {
            lib.write_audio(&id, "system-000000.flac", b"fLaC")?;
            lib.update(&id,json!({"tracks":[{"name":"system-000000.flac","start":0,"samples":300,"channel":"system"}]}))?;
        }
        ids.push(id);
    }
    let mut q = Queue(Some(Batch {
        pending: ids.clone(),
        phase: Phase::Complete,
        issues: vec![("bad.webm".into(), "header".into())],
        ..Default::default()
    }));
    q.retry(&lib, ModelId::WhisperTurbo);
    let s = q.0.as_mut().unwrap();
    assert_eq!(s.model, Some(ModelId::WhisperTurbo));
    assert_eq!(s.total, 2);
    assert!(matches!(&s.work[0],Item::Saved(id) if *id==ids[1]));
    assert!(matches!(&s.work[1],Item::Saved(id) if *id==ids[2]));
    s.stopped();
    assert_eq!(s.pending, ids[1..=2]);
    Ok(())
}
