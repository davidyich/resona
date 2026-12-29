#[path = "sync/b3.rs"]
mod b3;
mod support;
use resona_library::{Entry, Error, Library, Result, sync::*};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, process::Command};
use tempfile::tempdir;
use uuid::Uuid;

const NAME: &str = "mic-000001.flac";
const ID: &str = "b7bd2362-49d5-4927-9c44-e71f8a11e97e";

fn digest(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}
fn object_id(bytes: &[u8]) -> String {
    digest(&[format!("blob {}\0", bytes.len()).as_bytes(), bytes].concat())
}
#[derive(Default)]
struct Remote {
    blobs: HashMap<String, Vec<u8>>,
    manifest: Option<String>,
    races: u8,
    identity: Option<String>,
}

impl Transport for Remote {
    fn verify_connection(&mut self) -> Result<String> {
        Ok(self.identity.clone().unwrap_or_else(|| "test".into()))
    }
    fn head(&mut self, init: bool) -> Result<Option<Head>> {
        Ok((init || self.manifest.is_some()).then(|| Head {
            tree: String::new(),
            commit: "0".into(),
            manifest: self.manifest.clone(),
        }))
    }
    fn read_blob(&mut self, sha: &str) -> Result<Vec<u8>> {
        self.blobs.get(sha).cloned().ok_or(Error::NotFound)
    }
    fn write_blob(&mut self, bytes: &[u8]) -> Result<String> {
        let id = object_id(bytes);
        self.blobs.insert(id.clone(), bytes.to_vec());
        Ok(id)
    }
    fn publish(&mut self, head: &Head, manifest: &str, _: &[String]) -> Result<bool> {
        assert_eq!(head.manifest, self.manifest);
        if self.races > 0 {
            self.races -= 1;
            return Ok(false);
        }
        self.manifest = Some(manifest.to_string());
        Ok(true)
    }
}

fn options() -> Options<'static> {
    Options {
        encrypted: false,
        passphrase: "",
        audio: true,
        mode: Mode::Normal,
    }
}

#[test]
#[ignore = "Runs original Vault through Node and tsx against synthetic files only"]
fn plain_vault_legacy_settings_edits_mirrors_history_and_removals() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let local = root.join("vault");
    let id = "2e47760e-20b2-4c0a-aad7-f5b9c9b9f1c8";
    let project = "080a92de-1257-4423-bd2a-40208c17ea34";
    let second = "13c3aa9a-afda-43a8-88df-791175e1c20d";
    let reference = |action| -> Result<()> {
        let output = Command::new("node")
            .args(["--import", "tsx", "tests/interop.mjs", action])
            .arg(root)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    let read = |name| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(root.join(name))?)?) };
    let compare = |lib: &Library, files, mirrors| -> Result<()> {
        assert!(!local.join("master.key").exists());
        assert_eq!(json!(lib.managed_files()?), read(files)?);
        for (name, value) in read(mirrors)?.as_object().unwrap() {
            assert_eq!(fs::read_to_string(local.join(name))?, *value);
        }
        assert_eq!(
            fs::read_to_string(local.join(id).join("transcript.txt"))?,
            lib.get(id).unwrap().readable_transcript()
        );
        Ok(())
    };
    reference("plain-seed")?;
    let prior = read("plain-entry")?;
    let mut lib = Library::open_writable(&local)?;
    compare(&lib, "plain-files", "plain-objects")?;
    assert_eq!(
        revision(&prior),
        revision(&serde_json::to_value(lib.get(id).unwrap())?)
    );
    for (field, expected) in read("legacy-fields")?.as_object().unwrap() {
        assert_eq!(lib.settings()[field], *expected, "legacy field {field}");
    }
    let copy = local.join(id).join("transcript.txt");
    let modified = fs::metadata(&copy)?.modified()?;
    lib.update_settings(json!({
        "taskStatuses":[], "keys":{"openai":"rotated"}, "schedules":{"daily":{"time":"19:42"}}
    }))?;
    assert_eq!(fs::metadata(&copy)?.modified()?, modified);
    let mut objects = lib.get(id).unwrap().objects.clone();
    for task in &objects[2..4] {
        assert_eq!(task["status"], "active");
        assert_eq!(task["future"]["score"], 0.9);
    }
    objects.pop();
    lib.update(id, json!({"title":"Из Rust","objects":objects}))?;
    lib.remove(project)?;
    lib.complete_digest("daily", "2026-12-18")?;
    assert_eq!(lib.last_digest("weekly")?.as_deref(), Some("2026-W50"));
    let source = lib.get(id).unwrap();
    let mut new = Entry::new("meeting", "Собрание");
    new.id = second.into();
    new.status = "ready".into();
    new.tracks = source.tracks.clone();
    new.segments = source.segments.clone();
    let audio = lib.audio_source(id)?;
    lib.put(new)?;
    for track in audio.tracks() {
        lib.write_audio(second, &track.name, &audio.read_audio(&track.name)?)?;
    }
    assert!(lib.available(second));
    fs::write(local.join(second).join("personal.txt"), b"keep")?;
    let mut remote = Remote::default();
    let base = canonical(&json!({"version":1,"items":[[prior,[]]]}));
    remote.manifest = Some(remote.write_blob(base.as_bytes())?);
    assert_eq!(
        synchronize(&mut lib, &mut remote, options())?,
        Report {
            pushed: 3,
            pulled: 0
        }
    );
    assert_eq!(
        synchronize(&mut lib, &mut remote, options())?,
        Report::default()
    );
    drop(lib);
    reference("plain-verify")?;
    let lib = Library::open(&local)?;
    compare(&lib, "final-files", "final-objects")?;
    assert_eq!(
        revision(&read("after-beta")?),
        revision(&serde_json::to_value(lib.get(id).unwrap())?)
    );
    assert!(lib.get(project).is_none() && lib.get(second).is_none());
    assert!(!local.join(second).join("transcript.txt").exists());
    assert!(!local.join(second).join(NAME).exists());
    assert_eq!(fs::read(local.join(second).join("personal.txt"))?, b"keep");
    Ok(())
}

#[test]
fn interrupted_pull_is_retryable_and_never_adopts_an_unverified_password() -> Result<()> {
    let (a, b) = (tempdir()?, tempdir()?);
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut e = Entry::new("meeting", "Синтетика");
    e.id = ID.into();
    left.put(e)?;
    let fid = Uuid::new_v4().to_string();
    left.add_attachment(ID, &fid, b"secret-contents", None)?;
    left.update(
        ID,
        json!({"status":"ready","objects":[{"id":"f","type":"file","title":"File","at":0,
        "file":{"id":fid,"name":"file.md","size":15,"mime":"text/markdown"}}]}),
    )?;
    let other = "system-000002.flac";
    let audio = vec![7u8; 6 * 1024 * 1024];
    assert!(matches!(
        left.write_audio(ID, NAME, &vec![0; audio.len() + 1]),
        Err(Error::InvalidEntry)
    ));
    left.write_audio(ID, NAME, &audio)?;
    left.write_audio(ID, other, b"another")?;
    right.update_settings(json!({"keys":{"deepseek":"test-secret"}}))?;
    let original = right.library_password()?;
    right.enable_encryption(&support::TestKeychain, Some(&original))?;
    let password = "Fixture archive password";
    let options = |mode| Options {
        passphrase: password,
        mode,
        encrypted: true,
        audio: true,
    };
    let mut remote = Remote::default();
    synchronize(&mut left, &mut remote, options(Mode::New))?;
    assert_eq!(remote.blobs.len(), 3);
    let raw = &remote.blobs[remote.manifest.as_ref().unwrap()];
    let env = resona_library::crypto::Envelope::open(true, password, Some(raw))?;
    let manifest = Manifest::decode(raw, &env)?;
    assert_eq!(manifest.items[0].0["objects"][0]["file"]["name"], "file.md");
    let second = manifest.items[0]
        .1
        .iter()
        .find(|f| f.0 == other)
        .unwrap()
        .2
        .clone();
    let before = fs::read_dir(b.path())?.count();
    let removed = remote.blobs.remove(&second).unwrap();
    assert!(matches!(
        synchronize(&mut right, &mut remote, options(Mode::Existing)),
        Err(Error::NotFound)
    ));
    assert_eq!(fs::read_dir(b.path())?.count(), before);
    remote.blobs.insert(second.clone(), vec![1, 2, 3]);
    assert!(synchronize(&mut right, &mut remote, options(Mode::Existing)).is_err());
    assert!(right.get(ID).is_none());
    assert_eq!(right.library_password()?, original);
    remote.blobs.insert(second, removed);
    let pending = SyncSnapshot::capture(&right)?.transfer(&mut remote, options(Mode::Existing))?;
    assert!(fs::read_dir(b.path())?.count() > before);
    drop(pending);
    assert_eq!(fs::read_dir(b.path())?.count(), before);
    assert!(!b.path().join(".resona-recovery").exists());
    drop(right);
    let mut right = Library::open_writable_with_password(b.path(), &original)?;
    synchronize(&mut right, &mut remote, options(Mode::Existing))?;
    assert_eq!(right.read_audio(ID, NAME)?, audio);
    assert_eq!(right.read_audio(ID, other)?, b"another");
    assert!(right.attachment(ID, &fid, false)?.is_none());
    assert_eq!(right.library_password()?.as_str(), password);
    assert_eq!(
        Library::open_with_password(b.path(), password)?
            .get(ID)
            .unwrap()
            .title,
        "Синтетика"
    );
    assert_eq!(right.settings()["keys"]["deepseek"], "test-secret");
    Ok(())
}

#[test]
fn deleted_object_variants_are_archived_once_and_do_not_hide_another_mention() -> Result<()> {
    let (a, b) = (tempdir()?, tempdir()?);
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut remote = Remote::default();
    let mut e = Entry::new("note", "First");
    e.status = "ready".into();
    e.id = ID.into();
    e.objects
        .push(json!({"id":"object1","type":"term","title":"One","at":0}));
    left.put(e.clone())?;
    e.id = Uuid::new_v4().to_string();
    e.title = "Second".into();
    let second = e.id.clone();
    left.put(e)?;
    left.update_settings(json!({"showObjects":true}))?;
    synchronize(&mut left, &mut remote, options())?;
    synchronize(&mut right, &mut remote, options())?;
    left.remove_object(ID, left.get(ID).unwrap().updated_at, "object1")?;
    right.update(
        ID,
        json!({"objects":[{"id":"object1","type":"term","title":"Stale edit","at":0}]}),
    )?;
    synchronize(&mut left, &mut remote, options())?;
    synchronize(&mut right, &mut remote, options())?;
    synchronize(&mut left, &mut remote, options())?;
    for lib in [&left, &right] {
        let groups = resona_library::objects::groups(lib);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].primary.entry.id, second);
        assert_eq!(groups[0].occurrences.len(), 1);
        for e in lib.entries().into_iter().filter(|e| e.id != second) {
            assert!(e.objects.is_empty());
            assert_eq!(e.extra["syncDeletedObjects"].as_array().unwrap().len(), 2);
        }
    }
    let stable = remote.manifest.clone().unwrap();
    for lib in [&mut left, &mut right] {
        assert_eq!(synchronize(lib, &mut remote, options())?, Report::default());
    }
    assert_eq!(remote.manifest.as_deref(), Some(stable.as_str()));
    let saved: Value = serde_json::from_slice(&remote.blobs[&stable])?;
    let archive = saved["objectArchive"].as_array().unwrap();
    assert_eq!(archive.len(), 2);
    assert!(archive.iter().all(|v| v["entryId"] == ID));
    assert!(archive.iter().any(|v| v["object"]["title"] == "Stale edit"));
    Ok(())
}

#[test]
fn portable_settings_merge_independent_fields_first_writer_wins_whole_lists() -> Result<()> {
    let (a, b) = (tempdir()?, tempdir()?);
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut remote = Remote::default();
    let base = json!({"theme":"system","accent":"orange","vocabulary":[],"taskStatuses":[],
        "models":{"openai":"original","deepseek":"original"},"showObjects":true,
        "excludedAnalysisTypes":[], "meetingKeys":{"key":"LOCAL_ONLY"},"mic":"LOCAL_ONLY",
        "cliEnabled":true, "keys":{"token":"LOCAL_ONLY"},"autoSync":true,"repo":"LOCAL_ONLY",
        "syncEndpoint":"LOCAL_ONLY","schedules":{"weekly":{"time":"08:00","enabled":true,"model":"test"}}});
    left.update_settings(base)?;
    right.update_settings(json!({"cliEnabled":false,"mic":"B", "keys":{"openai":"B"},"schedules":{"weekly":{"enabled":false}}}))?;
    synchronize(&mut left, &mut remote, options())?;
    synchronize(
        &mut right,
        &mut remote,
        Options {
            mode: Mode::Existing,
            ..options()
        },
    )?;
    let first = json!([{"term":"One","aliases":["First"]}]);
    left.update_settings(
        json!({"theme":"light","vocabulary":first,"models":{"openai":"left"},"tinyasrLanguages":"en,uk",
        "uiLanguage":"pt","dictation":"whisperSmall","language":"zh,es,pt",
        "excludedAnalysisTypes":["person","custom:first"]}),
    )?;
    right.update_settings(json!({"theme":"dark","accent":"blue","models":{"deepseek":"right"},
        "vocabulary":[{"term":"Two","aliases":["Second"]}],"excludedAnalysisTypes":["project","custom:second"]}))?;
    synchronize(&mut left, &mut remote, options())?;
    synchronize(&mut right, &mut remote, options())?;
    synchronize(&mut left, &mut remote, options())?;
    for lib in [&left, &right] {
        let p = lib.settings();
        assert_eq!(p["theme"], "light");
        assert_eq!(p["accent"], "blue");
        assert_eq!(p["tinyasrLanguages"], "en,uk");
        assert_eq!(p["uiLanguage"], "pt");
        assert_eq!(p["dictation"], "whisperSmall");
        assert_eq!(p["language"], "zh,es,pt");
        assert_eq!(p["vocabulary"], first);
        assert_eq!(p["models"]["openai"], "left");
        assert_eq!(p["models"]["deepseek"], "right");
        let excluded = p["excludedAnalysisTypes"].as_array().unwrap();
        assert_eq!(excluded.len(), 3);
        for key in ["person", "project", "custom:first"] {
            assert!(excluded.iter().any(|v| v == key));
        }
    }
    assert_eq!(right.settings()["mic"], "B");
    assert_eq!(right.settings()["keys"]["openai"], "B");
    assert_eq!(right.settings()["schedules"]["weekly"]["enabled"], false);
    let raw = &remote.blobs[remote.manifest.as_ref().unwrap()];
    let text = String::from_utf8_lossy(raw);
    for value in [
        "LOCAL_ONLY",
        "cliEnabled",
        "meetingKeys",
        "weekly.enabled",
        "syncEndpoint",
        "autoSync",
        "repo",
    ] {
        assert!(!text.contains(value), "unexpected {value}")
    }
    Ok(())
}

#[test]
fn background_sync_checks_revision_before_publishing_staged_files() -> Result<()> {
    let a = tempdir()?;
    let b = tempdir()?;
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut remote = Remote::default();
    assert!(!check_connection(&mut remote, options())?);
    assert!(remote.blobs.is_empty());
    let mut note = Entry::new("note", "First");
    note.id = ID.into();
    note.status = "ready".into();
    left.put(note)?;
    left.write_audio(ID, NAME, b"incoming")?;
    synchronize(&mut left, &mut remote, options())?;
    assert!(check_connection(&mut remote, options())?);
    let before = fs::read_dir(b.path())?.count();
    let snapshot = SyncSnapshot::capture(&right)?;
    let (mut pending, mut remote) =
        std::thread::spawn(move || (snapshot.transfer(&mut remote, options()).unwrap(), remote))
            .join()
            .unwrap();
    assert!(right.get(ID).is_none());
    assert!(!right.root().join(ID).exists());
    // A recorder acquired the exact ID whose incoming audio is staged.
    let mut draft = Entry::new("meeting", "New recording while syncing");
    draft.id = ID.into();
    let draft_id = draft.id.clone();
    right.put(draft)?;
    assert!(matches!(pending.advance(&mut right), Err(Error::Changed)));
    assert!(matches!(pending.advance(&mut right), Err(Error::Changed)));
    drop(pending);
    assert_eq!(fs::read_dir(b.path())?.count(), before + 1);
    assert_eq!(right.get(&draft_id).unwrap().status, "recording");
    right.discard_draft(&draft_id)?;
    assert!(!right.root().join(ID).exists());
    let pending = SyncSnapshot::capture(&right)?.transfer(&mut remote, options())?;
    assert_eq!(pending.commit(&mut right)?.pulled, 1);
    assert_eq!(right.read_audio(ID, NAME)?, b"incoming");
    Ok(())
}

#[test]
fn devices_converge_without_dropping_an_edited_record_or_sharing_credentials() -> Result<()> {
    let a = tempdir()?;
    let b = tempdir()?;
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut remote = Remote {
        races: 1,
        ..Default::default()
    };
    left.update_settings(json!({"keys":{"token":"private"},"theme":"dark","schedules":{"daily":{"enabled":true,"time":"10:05"}}}))?;
    let mut note = Entry::new("note", "First");
    note.id = ID.into();
    note.status = "ready".into();
    left.put(note)?;
    left.write_audio(ID, NAME, b"one")?;
    let draft = Entry::new("meeting", "unpublished");
    left.put(draft)?;
    assert_eq!(synchronize(&mut left, &mut remote, options())?.pushed, 1);
    let bytes = remote.read_blob(remote.manifest.clone().unwrap().as_str())?;
    let s = String::from_utf8(bytes).unwrap();
    assert!(!s.contains("private") && !s.contains("unpublished") && !s.contains("enabled"));
    assert_eq!(synchronize(&mut right, &mut remote, options())?.pulled, 1);
    assert_eq!(right.settings()["theme"], "dark");
    assert_eq!(right.read_audio(ID, NAME)?, b"one");
    left.remove(ID)?;
    right.update(ID, json!({"notes":"retain me"}))?;
    synchronize(&mut left, &mut remote, options())?;
    synchronize(&mut right, &mut remote, options())?;
    synchronize(&mut left, &mut remote, options())?;
    let copy = &right.entries()[0];
    assert!(left.get(ID).is_none());
    assert_eq!(copy.extra["syncConflictOf"], ID);
    assert_eq!(left.get(&copy.id).unwrap().notes, "retain me");
    assert_eq!(left.read_audio(&copy.id, NAME)?, b"one");
    assert_eq!(
        synchronize(&mut right, &mut remote, options())?,
        Report::default()
    );
    Ok(())
}

#[test]
fn unchanged_sync_reuses_audio_and_later_edits_are_detected() -> Result<()> {
    let temp = tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let mut note = Entry::new("note", "checksum test");
    note.id = ID.into();
    note.status = "ready".into();
    lib.put(note)?;
    let mut remote = Remote::default();
    for (i, payload) in [b"first".as_slice(), b"other", b"external replacement"]
        .iter()
        .enumerate()
    {
        if i == 2 {
            fs::write(temp.path().join(ID).join(NAME), payload)?;
        } else {
            lib.write_audio(ID, NAME, payload)?;
        }
        let output = synchronize(&mut lib, &mut remote, options())?;
        assert!(output.pushed >= 1);
        assert_eq!(
            synchronize(&mut lib, &mut remote, options())?,
            Report::default()
        );
        let raw = remote.read_blob(remote.manifest.clone().unwrap().as_str())?;
        let manifest: Value = serde_json::from_slice(&raw)?;
        let items = manifest["items"].as_array().unwrap();
        assert_eq!(items.len(), i + 1);
        assert!(items.iter().any(|entry| entry[1][0][1] == digest(payload)));
    }
    Ok(())
}

#[test]
fn exhausted_retries_and_changed_orphan_audio_do_not_overwrite_local_state() -> Result<()> {
    let a = tempdir()?;
    let b = tempdir()?;
    let mut left = Library::open_writable(a.path())?;
    let mut right = Library::open_writable(b.path())?;
    let mut remote = Remote {
        races: 5,
        ..Default::default()
    };
    let mut note = Entry::new("note", "origin");
    note.id = ID.into();
    note.status = "ready".into();
    left.put(note)?;
    left.write_audio(ID, NAME, b"source")?;
    assert!(matches!(
        synchronize(&mut left, &mut remote, options()),
        Err(Error::Changed)
    ));
    assert!(remote.manifest.is_none());
    synchronize(&mut left, &mut remote, options())?;
    right.write_audio(ID, NAME, b"unclaimed")?;
    assert!(matches!(
        synchronize(&mut right, &mut remote, options()),
        Err(Error::Changed)
    ));
    assert!(right.get(ID).is_none());
    assert_eq!(right.read_audio(ID, NAME)?, b"unclaimed");
    Ok(())
}

#[test]
#[ignore = "Runs original TypeScript via Node and tsx"]
fn native_conflict_manifest_matches_beta16_byte_for_byte() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let local = root.join("native");
    let reference = root.join("reference");
    let mut entry = Entry::new("meeting", "local");
    entry.id = ID.into();
    entry.status = "ready".into();
    entry.updated_at = 100;
    entry.extra.insert(
        "syncDeletedObjects".into(),
        json!([{"object":{"id":"a","type":"task","title":"Old","at":0},"deletedAt":99}]),
    );
    let mut two = Entry::new("note", "Additional");
    two.status = "ready".into();
    two.id = Uuid::new_v4().to_string();
    for path in [&local, &reference] {
        let mut lib = Library::open_writable(path)?;
        lib.put(entry.clone())?;
        lib.put(two.clone())?;
        lib.write_audio(ID, NAME, b"left chunk")?;
    }
    let track = b"right chunk";
    let mut other = entry;
    other.extra.clear();
    other
        .objects
        .push(json!({"id":"a","type":"task","title":"Edited","at":0}));
    other.title = "remote".into();
    let disconnected = json!({"id":two.id,"deleted":true,"updatedAt":150});
    let settings = json!({"uiLanguage":"ru","models.openai":"test","accent":"orange","keys":{"token":"forbidden"},"ignored":true,
        "taskStatuses":[{"id":"todo2","name":"Waiting","token":"forbidden"}],"daily.time":"10:59","daily.enabled":true});
    let manifest = json!({"version":1,"items":[[other,[[NAME,digest(track),object_id(track)]]],[disconnected,[]]],"settings":settings});
    let bytes = canonical(&manifest).into_bytes();
    fs::write(root.join("remote.json"), &bytes)?;
    fs::write(root.join("remote.flac"), track)?;
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/merge.mjs"])
        .arg(root)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let read =
        |name: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(root.join(name))?)?) };
    let prefs = read("prefs.json")?;
    let mut lib = Library::open_writable(&local)?;
    lib.update_settings(prefs)?;
    let mut remote = Remote::default();
    remote.write_blob(track)?;
    remote.manifest = Some(remote.write_blob(&bytes)?);
    let report = synchronize(&mut lib, &mut remote, options())?;
    let raw = remote.read_blob(remote.manifest.clone().unwrap().as_str())?;
    assert_eq!(
        read("report.json")?,
        json!({"pushed":report.pushed,"pulled":report.pulled})
    );
    assert_eq!(
        String::from_utf8(raw).unwrap(),
        fs::read_to_string(root.join("expected.json"))?
    );
    assert_eq!(sanitize_settings(&settings), read("filtered.json")?);
    assert_eq!(portable_settings(lib.settings()), read("portable.json")?);
    Ok(())
}

#[test]
fn live_recording_does_not_invalidate_unrelated_upload_and_pull() -> Result<()> {
    for kind in ["meeting", "note"] {
        let a = tempdir()?;
        let b = tempdir()?;
        let mut here = Library::open_writable(a.path())?;
        let mut other = Library::open_writable(b.path())?;
        let mut remote = Remote::default();
        let mut incoming = Entry::new("note", "incoming");
        incoming.status = "ready".into();
        let incoming_id = incoming.id.clone();
        other.put(incoming)?;
        other.write_audio(&incoming_id, NAME, b"incoming audio")?;
        synchronize(&mut other, &mut remote, options())?;
        let mut sent = Entry::new("note", "outgoing");
        sent.status = "ready".into();
        let sent_id = sent.id.clone();
        here.put(sent)?;
        let live = Entry::new(kind, "private draft");
        let id = live.id.clone();
        here.put(live)?;
        let snapshot = SyncSnapshot::capture(&here)?;
        here.write_audio(&id, NAME, b"private audio")?;
        let pending = snapshot.transfer(&mut remote, options())?;
        here.update(&id, json!({"recordingNotes":"keep typing"}))?;
        let report = pending.commit(&mut here)?;
        assert_eq!((report.pushed, report.pulled), (1, 1));
        assert_eq!(here.read_audio(&incoming_id, NAME)?, b"incoming audio");
        assert_eq!(here.read_audio(&id, NAME)?, b"private audio");
        assert_eq!(
            here.get(&id).unwrap().recording_notes.as_deref(),
            Some("keep typing")
        );
        assert!(
            !remote
                .blobs
                .values()
                .any(|b| String::from_utf8_lossy(b).contains("private"))
        );
        synchronize(&mut other, &mut remote, options())?;
        assert!(other.get(&sent_id).is_some() && other.get(&id).is_none());
        let pending = SyncSnapshot::capture(&here)?.transfer(&mut remote, options())?;
        if kind == "meeting" {
            here.update(&id, json!({"status":"pending"}))?;
        } else {
            here.discard_draft(&id)?;
        }
        pending.commit(&mut here)?;
        let report = synchronize(&mut here, &mut remote, options())?;
        assert_eq!(report.pushed, usize::from(kind == "meeting"));
        synchronize(&mut other, &mut remote, options())?;
        assert_eq!(other.get(&id).is_some(), kind == "meeting");
        if kind == "meeting" {
            assert_eq!(other.read_audio(&id, NAME)?, b"private audio");
        }
    }
    Ok(())
}

#[test]
fn a_remote_id_collision_never_replaces_live_audio_or_claims_a_common_version() -> Result<()> {
    let (a, b) = (tempdir()?, tempdir()?);
    let mut here = Library::open_writable(a.path())?;
    let mut other = Library::open_writable(b.path())?;
    let mut remote = Remote::default();
    let mut ready = Entry::new("note", "remote original");
    ready.status = "ready".into();
    ready.id = ID.into();
    other.put(ready)?;
    other.write_audio(ID, NAME, b"remote")?;
    synchronize(&mut other, &mut remote, options())?;
    let mut draft = Entry::new("note", "local draft");
    draft.id = ID.into();
    here.put(draft)?;
    here.write_audio(ID, NAME, b"local")?;
    let mut separate = Entry::new("note", "unrelated");
    separate.status = "ready".into();
    here.put(separate)?;
    let report = synchronize(&mut here, &mut remote, options())?;
    assert_eq!((report.pushed, report.pulled), (1, 0));
    assert_eq!(here.read_audio(ID, NAME)?, b"local");
    assert_eq!(here.get(ID).unwrap().status, "recording");
    synchronize(&mut other, &mut remote, options())?;
    assert_eq!(other.read_audio(ID, NAME)?, b"remote");
    here.update(ID, json!({"status":"pending"}))?;
    synchronize(&mut here, &mut remote, options())?;
    assert!(here.entries().iter().any(|e| e.title == "remote original"));
    assert!(here.entries().iter().any(|e| e.title == "local draft"));
    Ok(())
}

#[test]
fn an_edit_to_a_published_item_still_invalidates_a_staged_pull() -> Result<()> {
    let (a, b) = (tempdir()?, tempdir()?);
    let mut here = Library::open_writable(a.path())?;
    let mut other = Library::open_writable(b.path())?;
    let mut remote = Remote::default();
    let mut ready = Entry::new("note", "first");
    ready.id = ID.into();
    ready.status = "ready".into();
    other.put(ready)?;
    synchronize(&mut other, &mut remote, options())?;
    synchronize(&mut here, &mut remote, options())?;
    other.update(ID, json!({"title":"remote"}))?;
    synchronize(&mut other, &mut remote, options())?;
    let pending = SyncSnapshot::capture(&here)?.transfer(&mut remote, options())?;
    here.update(ID, json!({"title":"local"}))?;
    assert!(matches!(pending.commit(&mut here), Err(Error::Changed)));
    assert_eq!(here.get(ID).unwrap().title, "local");
    Ok(())
}
