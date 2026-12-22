//! Stop only a dedicated copy of the test harness, with live PCM and a
//! pending entry. No close, finish, drain or Drop runs in the recording child.
use super::{Source, Update, Worker, helper, store};
use anyhow::{Context as _, Result, ensure};
use resona_audio::{BLOCK, Channel, Kind, Recorder, decode};
use resona_library::{Entry, Keychain, Library};
use serde_json::json;
use std::{
    env, fs,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) struct MockKeys;
impl Keychain for MockKeys {
    fn encrypt_string(&self, value: &str) -> resona_library::Result<Vec<u8>> {
        Ok(value.bytes().rev().collect())
    }

    fn decrypt_string(&self, bytes: &[u8]) -> resona_library::Result<String> {
        String::from_utf8(bytes.iter().rev().copied().collect())
            .map_err(|_| resona_library::Error::Locked)
    }
}

const CHILD_MODE: &str = "RESONA_CRASH_TEST_CHILD";
const CHANNELS: [(Channel, &str, i16); 2] = [
    (Channel::Mic, "mic", 123),
    (Channel::System, "system", -456),
];

fn samples(seed: i16) -> Vec<i16> {
    (0..BLOCK).map(|i| seed + (i % 257) as i16).collect()
}

#[cfg(windows)]
#[test]
#[ignore = "hidden GPUI host, synthetic FLAC in an isolated library"]
fn hidden_write_failure_stops_capture_and_keeps_the_last_committed_track() -> Result<()> {
    use crate::compact::render_test::hidden_steps;
    use resona_audio::{Track, encode};
    let temp = tempfile::tempdir()?;
    let mut pending = None::<String>;
    let bytes = b"# The only committed material";
    hidden_steps(
        |_, _| gpui::div(),
        move |root, _, cx| {
            root.update(cx, |app, cx| {
                if let Some(id) = pending.as_deref() {
                    if app.media.active.is_some() {
                        return Ok(false);
                    }
                    let entry = app
                        .profile
                        .library
                        .get(id)
                        .context("attachment-only recording lost")?;
                    ensure!(entry.status == "failed" && entry.tracks.is_empty());
                    ensure!(entry.objects.len() == 1 && app.error.is_some());
                    let key = entry.objects[0]["id"]
                        .as_str()
                        .context("missing attachment ID")?;
                    ensure!(
                        app.profile.library.attachment(id, key, false)?.as_deref()
                            == Some(&bytes[..])
                    );
                    return Ok(true);
                }
                let id = app.synthetic_recording(cx)?;
                let control = app.media.active.as_ref().unwrap().control.clone();
                let pcm = [512; 320];
                let track = |i| {
                    Update::Track(
                        Track {
                            channel: Channel::Mic,
                            name: format!("mic-{i:06}.flac"),
                            start: 20. * f64::from(i),
                            samples: pcm.len(),
                        },
                        encode(&pcm).unwrap(),
                    )
                };
                ensure!(!app.receive(&id, false, track(0), cx));
                let occupied = app.profile.library.root().join(&id).join("mic-000001.flac");
                fs::create_dir(&occupied)?;
                ensure!(app.receive(&id, false, track(1), cx));
                ensure!(occupied.is_dir() && control.stopped_at().is_some() && app.error.is_some());
                let entry = app
                    .profile
                    .library
                    .get(&id)
                    .context("committed track lost")?;
                ensure!(
                    entry.status == "failed" && entry.duration == 20. && entry.tracks.len() == 1
                );
                ensure!(entry.extra.get("incompleteAudio") == Some(&json!(true)));
                ensure!(
                    decode(
                        &app.profile.library.read_audio(&id, &entry.tracks[0].name)?,
                        pcm.len()
                    )? == pcm
                );
                ensure!(app.receive(&id, false, Update::Done(Ok(false)), cx));
                ensure!(app.profile.library.get(&id).unwrap().status == "failed");

                // A failed first FLAC must stop capture immediately, even when a
                // user-selected attachment still needs to finish publishing.
                app.error = None;
                let id = app.synthetic_recording(cx)?;
                let control = app.media.active.as_ref().unwrap().control.clone();
                let path = temp.path().join("notes.md");
                fs::write(&path, bytes)?;
                app.attach_recording_files(&[path], cx);
                fs::create_dir_all(app.profile.library.root().join(&id).join("mic-000000.flac"))?;
                ensure!(app.receive(&id, false, track(0), cx));
                ensure!(control.stopped_at().is_some());
                ensure!(app.media.active.is_some(), "attachment was abandoned");
                ensure!(app.receive(&id, false, Update::Done(Ok(false)), cx));
                pending = Some(id);
                Ok(false)
            })
        },
    )
}

fn marks() -> serde_json::Value {
    json!([{"from":3, "to":9, "href":"#resona-object-alpha"},
           {"from":10, "to":15, "href":"#resona-entry-plan"}])
}

fn child(encrypted: bool, partial: bool) -> Result<()> {
    let root = env::current_dir()?.join("library");
    fs::create_dir(&root)?;
    let mut lib = Library::open_exclusive(&root, || Library::open_writable(&root))?;
    if encrypted {
        lib.enable_encryption(&MockKeys, None)?;
    }
    let mut entry = Entry::new("meeting", "Synthetic");
    entry.recording_notes = Some("🚀\n@Alpha @Plan ".into());
    entry.extra.insert("recordingMentions".into(), marks());
    entry.extra.insert("titleSource".into(), json!("manual"));
    let id = entry.id.clone();
    lib.put(entry)?;
    for status in ["importing", "processing"] {
        let mut other = Entry::new("note", status);
        other.status = status.into();
        lib.put(other)?;
    }

    let mut recorder = Recorder::new(Kind::Meeting, true);
    let (sender, events) = async_channel::bounded(8);
    let mut writer = Worker {
        sender,
        control: Default::default(),
    }
    .writer()?;
    for (channel, _, seed) in CHANNELS {
        for chunk in recorder.push(channel, 0., &samples(seed))? {
            writer.push(chunk)?;
        }
        let Update::Track(track, bytes) = events.recv_blocking()? else {
            anyhow::bail!("missing FLAC");
        };
        store(&mut lib, &id, track, &bytes)?;
        if partial {
            ensure!(
                recorder
                    .push(channel, 30_000., &vec![7; BLOCK / 2])?
                    .is_empty()
            );
        }
    }
    // Signal only after both manifests are durable. Keep the writer and the
    // unfinished PCM alive until the parent terminates this process.
    fs::write("capture-ready", [])?;
    std::io::stdin().read_exact(&mut [0])?;
    anyhow::bail!("recording child unexpectedly resumed")
}

#[test]
fn abrupt_exit_at_a_flac_boundary_and_mid_block_keeps_only_committed_channels() -> Result<()> {
    if let Ok(mode) = env::var(CHILD_MODE) {
        return child(mode.starts_with("encrypted"), mode.ends_with("partial"));
    }
    for mode in ["plain", "plain-partial", "encrypted", "encrypted-partial"] {
        let dir = tempfile::tempdir()?;
        let test = "media::recovery::abrupt_exit_at_a_flac_boundary_and_mid_block_keeps_only_committed_channels";
        let mut capture = Command::new(env::current_exe()?)
            .args(["--exact", test, "--nocapture"])
            .env(CHILD_MODE, mode)
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .spawn()?;
        let ready = dir.path().join("capture-ready");
        let limit = Instant::now() + Duration::from_secs(30);
        while !ready.exists() && Instant::now() < limit {
            if let Some(status) = capture.try_wait()? {
                anyhow::bail!("{mode}: recording exited before termination: {status}");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let reached_checkpoint = ready.exists();
        capture.kill()?;
        let termination = capture.wait()?;
        ensure!(
            reached_checkpoint,
            "{mode}: capture did not reach checkpoint"
        );
        ensure!(!termination.success(), "{mode}: child was not terminated");
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            ensure!(termination.signal() == Some(9), "{mode}: {termination}");
        }

        let root = dir.path().join("library");
        let open = || {
            Library::open_exclusive(&root, || {
                Library::open_with_keychain(&root, &MockKeys, true)
            })
        };
        let before = Library::open_with_keychain(&root, &MockKeys, false)?;
        ensure!(before.encrypted() == mode.starts_with("encrypted"));
        let mut states: Vec<_> = before
            .entries()
            .into_iter()
            .map(|e| e.status.as_str())
            .collect();
        states.sort_unstable();
        ensure!(states == ["importing", "processing", "recording"]);
        let originals: Vec<_> = before.entries().into_iter().cloned().collect();
        let meeting = originals
            .iter()
            .find(|e| e.kind == "meeting")
            .context("missing meeting")?;
        let saved: Vec<_> = meeting
            .tracks
            .iter()
            .map(|t| before.read_audio(&meeting.id, &t.name))
            .collect::<resona_library::Result<_>>()?;
        drop(before);
        let restored = open()?;
        for mut original in originals.iter().cloned() {
            let recovered = restored
                .get(&original.id)
                .context("interrupted entry lost")?;
            original.status = "pending".into();
            original.extra.insert(
                "message".into(),
                json!("Работа была прервана. Сохранены доступные фрагменты."),
            );
            ensure!(recovered.updated_at > original.updated_at);
            original.updated_at = recovered.updated_at;
            ensure!(*recovered == original);
        }
        let e = restored
            .get(&meeting.id)
            .context("missing recovered meeting")?;
        ensure!(e.title == "Synthetic" && e.extra.get("titleSource") == Some(&json!("manual")));
        ensure!(e.recording_notes.as_deref() == Some("🚀\n@Alpha @Plan "));
        ensure!(e.extra.get("recordingMentions") == Some(&marks()));
        ensure!(e.duration == 30_000. && e.tracks.len() == 2);
        ensure!(restored.available(&e.id));
        for ((_, channel, seed), (track, original_flac)) in
            CHANNELS.into_iter().zip(e.tracks.iter().zip(saved))
        {
            ensure!(track.channel == channel);
            ensure!(track.start == 0. && track.samples == BLOCK);
            ensure!(track.name == format!("{channel}-000000.flac"));
            let bytes = restored.read_audio(&e.id, &track.name)?;
            ensure!(bytes == original_flac && decode(&bytes, BLOCK)? == samples(seed));
            ensure!(
                restored
                    .read_audio(&e.id, &format!("{channel}-000001.flac"))
                    .is_err()
            );
        }
        let recovered = e.clone();
        drop(restored);
        let reopened = open()?;
        ensure!(reopened.get(&recovered.id) == Some(&recovered));
    }
    Ok(())
}

#[test]
#[ignore = "uses bundled FFmpeg to generate and import a truncated WebM"]
fn truncated_import_emits_audio_that_survives_reopening() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("partial.webm");
    let output = Command::new(helper("ffmpeg")?)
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
        .output()?;
    ensure!(
        output.status.success() && !output.stdout.is_empty(),
        "could not generate WebM: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::write(&source, &output.stdout[..output.stdout.len() * 4 / 5])?;

    let root = dir.path().join("library");
    let mut lib = Library::open_writable(&root)?;
    let mut entry = Entry::new("meeting", "Partial import");
    entry.status = "importing".into();
    let id = entry.id.clone();
    lib.put(entry)?;
    let (sender, events) = async_channel::unbounded();
    Worker {
        sender,
        control: Default::default(),
    }
    .run(Source::File(source));
    let Update::Track(track, bytes) = events.try_recv()? else {
        anyhow::bail!("missing decoded audio");
    };
    ensure!(track.channel == Channel::System && track.start == 0.);
    ensure!((4200.0..6700.0).contains(&track.end_ms()));
    let pcm = decode(&bytes, track.samples)?;
    ensure!(pcm.len() == track.samples && pcm.iter().any(|&sample| sample != 0));
    let name = track.name.clone();
    let duration = track.end_ms();
    store(&mut lib, &id, track, &bytes)?;
    let Update::Done(result) = events.try_recv()? else {
        anyhow::bail!("missing decoder result");
    };
    ensure!(result?, "decoder did not report the truncated packet");
    // Simulate exit before the completion event updates the entry status.
    drop(lib);
    let restored = Library::open_writable(&root)?;
    let entry = restored.get(&id).context("interrupted import lost")?;
    ensure!(entry.status == "pending" && entry.duration == duration && entry.tracks.len() == 1);
    ensure!(restored.available(&id) && restored.read_audio(&id, &name)? == bytes);
    Ok(())
}
