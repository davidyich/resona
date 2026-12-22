use resona_library::{Entry, Error, Library, Result};
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;
mod support;

#[cfg(windows)]
#[test]
fn long_profile_path_keeps_the_recording_and_its_readable_copy() -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let temp = tempdir()?;
    let root = temp
        .path()
        .join("a".repeat(90))
        .join("б".repeat(96))
        .join("vault");
    let mut lib = Library::open_writable(&root)?;
    let mut note = Entry::new("note", "Synthetic");
    note.notes = "Initial".into();
    let id = note.id.clone();
    let path = root.join(&id).join("transcript.txt");
    assert!(path.as_os_str().encode_wide().count() > 260);
    lib.put(note)?;
    lib.write_audio(&id, "mic-000000.flac", b"fixture")?;
    let file = Uuid::new_v4().to_string();
    lib.add_attachment(&id, &file, b"old", None)?;
    lib.update(
        &id,
        json!({"status":"ready","objects":[{
            "id":"a","title":"Draft","type":"file","at":0,
            "file":{"id":file,"name":"draft.md","size":3,"mime":"text/markdown"}
        }]}),
    )?;
    assert!(
        path.exists() && !lib.transcript_error(),
        "initial TXT creation failed"
    );
    lib.update(&id, json!({"notes":"After edit"}))?;
    let rev = lib.read_markdown_attachment(&id, &file)?.revision;
    lib.save_markdown_attachment(&id, &file, rev, "edited")?;
    drop(lib);
    let reopened = Library::open_writable(&root)?;
    assert!(!reopened.transcript_error(), "updated TXT creation failed");
    let saved = reopened.get(&id).unwrap();
    assert_eq!(saved.notes, "After edit");
    let file = saved.objects[0]["file"]["id"].as_str().unwrap();
    assert_eq!(reopened.read_markdown_attachment(&id, file)?.text, "edited");
    assert_eq!(reopened.read_audio(&id, "mic-000000.flac")?, b"fixture");
    assert_eq!(fs::read_to_string(path)?, saved.readable_transcript());
    Ok(())
}

#[test]
fn column_removal_rolls_back_all_records_when_settings_changed_on_disk() -> Result<()> {
    let dir = tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    assert_eq!(lib.settings(), &json!({"markdownObjects":true}));
    assert!(!dir.path().join("master.key").exists());
    lib.update_settings(json!({"taskStatuses":[{"id":"review","name":"Review"}]}))?;
    for kind in ["meeting", "note"] {
        let mut item = Entry::new(kind, kind);
        item.status = "ready".into();
        item.objects = vec![json!({"id":kind,"title":"Review","type":"task","at":0,
            "status":"review","extensions":{"keep":true}})];
        lib.put(item)?;
    }
    let before = lib.shared_entries();
    let revision = lib.revision();
    let mut other = Library::open_writable(dir.path())?;
    other.update_settings(json!({"theme":"dark"}))?;
    assert!(matches!(
        lib.update_settings(json!({"taskStatuses":[]})),
        Err(Error::Changed)
    ));
    assert_eq!(lib.revision(), revision);
    assert_eq!(lib.shared_entries(), before);
    let reopened = Library::open(dir.path())?;
    assert_eq!(reopened.shared_entries(), before);
    assert_eq!(reopened.settings()["theme"], "dark");
    assert_eq!(reopened.settings()["taskStatuses"][0]["id"], "review");
    Ok(())
}

#[test]
fn reopened_digest_can_be_updated_but_a_stale_writer_cannot_undo_a_later_run() -> Result<()> {
    let dir = tempdir()?;
    let mut first = Library::open_writable(dir.path())?;
    first.complete_digest("weekly", "older")?;
    let mut second = Library::open_writable(dir.path())?;
    second.complete_digest("weekly", "newer")?;
    assert!(matches!(
        first.complete_digest("weekly", "stale"),
        Err(Error::Changed)
    ));
    assert_eq!(
        Library::open(dir.path())?.last_digest("weekly")?.as_deref(),
        Some("newer")
    );
    Ok(())
}

#[test]
fn encrypted_markdown_worker_rechecks_the_revision_and_discards_stale_files() -> Result<()> {
    let dir = tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    let e = Entry::new("note", "Drafts");
    let id = e.id.clone();
    lib.put(e)?;
    let fid = Uuid::new_v4().to_string();
    lib.add_attachment(&id, &fid, b"abc", None)?;
    lib.update(
        &id,
        json!({"status":"ready","objects":[{"id":"f","title":"Draft","type":"file","at":0,
       "file":{"id":fid,"name":"file.markdown","size":3,"mime":"text/markdown"}}]}),
    )?;
    let plain = lib.attachment_source(&id, &fid)?;
    lib.enable_encryption(&support::TestKeychain, None)?;
    assert!(matches!(plain.read(false), Err(Error::Changed)));
    let source = lib.attachment_source(&id, &fid)?;
    let rev = source.read_markdown()?.revision;
    let original = lib.managed_files()?;
    let staged = std::thread::spawn(move || source.stage_markdown(rev, "private"))
        .join()
        .unwrap()?;
    for path in fs::read_dir(dir.path().join(&id))? {
        assert!(!fs::read(path?.path())?.windows(7).any(|w| w == b"private"));
    }
    lib.update(&id, json!({"description":"Changed"}))?;
    assert!(matches!(lib.commit_markdown(staged), Err(Error::Changed)));
    assert_eq!(lib.managed_files()?, original);
    let current = lib.read_markdown_attachment(&id, &fid)?;
    assert_eq!(current.text, "abc");
    lib.save_markdown_attachment(&id, &fid, current.revision, "abc\nxyz")?;
    let actual = &lib.get(&id).unwrap().objects[0]["file"]["id"];
    assert_eq!(
        lib.read_markdown_attachment(&id, actual.as_str().unwrap())?
            .text,
        "abc\nxyz"
    );
    Ok(())
}

#[test]
fn background_attachment_handles_expire_and_segment_objects_keep_their_source() -> Result<()> {
    let dir = tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    let entry = Entry::new("meeting", "Overlapping");
    let id = entry.id.clone();
    lib.put(entry)?;
    let fid = Uuid::new_v4().to_string();
    let staged = fid.clone();
    let writer = lib.attachment_writer(&id)?;
    let bytes = b"# Notes\n";
    let writer = std::thread::spawn(move || -> Result<_> {
        writer.write(&staged, bytes, Some(b"thumb"))?;
        assert!(writer.write(&staged, b"other", None).is_err());
        Ok(writer)
    })
    .join()
    .unwrap()?;
    assert!(lib.attachment_source(&id, &fid).is_err());
    lib.update(
        &id,
        json!({
            "status":"ready","future":{"keep":true},
            "segments":[
                {"channel":"mic","text":"Local","start":100,"end":500},
                {"channel":"system","text":"Remote","start":100,"end":600}
            ],
            "objects":[{"id":"f","title":"File","type":"file","at":0,
                "file":{"id":fid,"name":"File.MD","size":bytes.len(),"mime":"text/markdown"}}]
        }),
    )?;
    assert!(lib.attachment_writer(&id).is_err());
    assert!(
        writer
            .write(&Uuid::new_v4().to_string(), b"stale", None)
            .is_err()
    );
    let source = lib.attachment_source(&id, &fid)?;
    let revision = std::thread::spawn(move || -> Result<_> {
        assert_eq!(source.name(), "File.MD");
        assert_eq!(source.read(false)?.unwrap(), bytes);
        assert_eq!(source.read(true)?.unwrap(), b"thumb");
        Ok(source.read_markdown()?.revision)
    })
    .join()
    .unwrap()?;
    let term = json!({"id":"source","type":"term","title":"Time","origin":"manual","at":0});
    lib.update_settings(json!({"showObjects":false}))?;
    assert!(
        lib.add_recording_object(&id, revision, Some(0), term.clone())
            .is_err()
    );
    lib.update_settings(json!({"showObjects":true}))?;
    assert!(
        lib.add_recording_object(&id, revision, Some(2), term.clone())
            .is_err()
    );
    lib.add_recording_object(&id, revision, Some(1), term.clone())?;
    let next = lib.get(&id).unwrap().updated_at;
    assert!(lib.add_recording_object(&id, next, Some(0), term).is_err());
    assert!(
        lib.save_markdown_attachment(&id, &fid, revision, "stale")
            .is_err()
    );
    let saved = Library::open(dir.path())?;
    let entry = saved.get(&id).unwrap();
    assert_eq!(entry.extra["future"]["keep"], true);
    assert_eq!(entry.objects[0]["file"]["id"], fid);
    assert_eq!(entry.objects[1]["at"].as_f64(), Some(100.));
    assert_eq!(entry.objects[1]["channel"], "system");
    assert!(!saved.read_markdown_attachment(&id, &fid)?.editable);
    let d = Entry::new("dictation", "Private");
    let did = d.id.clone();
    lib.put(d)?;
    assert!(lib.attachment_writer(&did).is_err());
    Ok(())
}

#[test]
fn readonly_keeps_unfinished_capture_and_writer_recovers_it_with_existing_audio() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    let entry = Entry::new("meeting", "Демо");
    let id = entry.id.clone();
    lib.put(entry)?;
    lib.write_audio(&id, "system-000017.flac", b"fLaC")?;
    lib.update(&id,json!({
        "tracks":[{"name":"system-000017.flac","start":0,"samples":300,"channel":"system","codec":{"future":12}}],
        "segments":[{"channel":"system","text":"Привет","start":61900,"end":63000,"speaker":2,"turnStart":true}],
        "notes":"α\nβ","recordingNotes":"世界","custom":{"keep":[12,null,true]}
    }))?;
    let file = root.join(format!("{id}.json"));
    let before = fs::read(&file)?;
    let copy = root.join(&id).join("transcript.txt");
    let mut reader = Library::open(root)?;
    assert_eq!(reader.get(&id).unwrap().status, "recording");
    assert!(matches!(reader.remove(&id), Err(Error::ReadOnly)));
    assert_eq!(fs::read(&file)?, before);
    assert!(!copy.exists());
    let writer = Library::open_writable(root)?;
    let item = writer.get(&id).unwrap();
    assert_eq!(item.status, "pending");
    assert_eq!(item.extra["custom"]["keep"], json!([12, null, true]));
    assert_eq!(item.tracks[0].extra["codec"]["future"], 12);
    assert_eq!(item.segments[0].extra["speaker"], 2);
    assert!(writer.available(&id));
    let source = writer.audio_source(&id)?;
    let worker = std::thread::spawn(move || {
        assert!(source.read_audio("mic-000003.flac").is_err());
        source.read_audio(&source.tracks()[0].name)
    });
    assert_eq!(worker.join().unwrap()?, b"fLaC");
    assert_eq!(writer.read_audio(&id, "system-000017.flac")?, b"fLaC");
    assert!(fs::read_to_string(copy)?.contains("[00:01:01] System: Привет\n"));
    assert!(matches!(
        lib.update(&id, json!({"notes":"stale"})),
        Err(Error::Changed)
    ));
    Ok(())
}

#[test]
fn recovery_preserves_attachment_only_and_notes_only_recordings() -> Result<()> {
    let safe = support::TestKeychain;
    for encrypted in [false, true] {
        let dir = tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        if encrypted {
            lib.enable_encryption(&safe, None)?;
        }

        let attachment = Entry::new("meeting", "Attachment");
        let attachment_id = attachment.id.clone();
        lib.put(attachment)?;
        let file_id = Uuid::new_v4().to_string();
        lib.add_attachment(&attachment_id, &file_id, b"abc", None)?;
        let objects = json!([{"id":"f","title":"Draft","type":"file","at":0,
            "file":{"id":file_id,"name":"file.markdown","size":3,"mime":"text/markdown"}}]);
        lib.update(&attachment_id, json!({"objects":objects}))?;

        let mut notes = Entry::new("note", "Voice note");
        notes.recording_notes = Some("First line\nSecond line".into());
        let notes_id = notes.id.clone();
        lib.put(notes)?;
        drop(lib);

        let before = Library::open_with_keychain(dir.path(), &safe, false)?;
        assert_eq!(before.entries().len(), 2);
        assert!(before.entries().iter().all(|e| e.status == "recording"));
        drop(before);

        let restored = Library::open_with_keychain(dir.path(), &safe, true)?;
        assert_eq!(restored.entries().len(), 2);
        assert!(
            restored
                .entries()
                .iter()
                .all(|e| { e.status == "pending" && e.duration == 0. && e.tracks.is_empty() })
        );
        let attachment = restored.get(&attachment_id).unwrap();
        assert_eq!(attachment.recording_notes, None);
        assert_eq!(json!(attachment.objects), objects);
        assert_eq!(
            restored
                .attachment(&attachment_id, &file_id, false)?
                .as_deref(),
            Some(b"abc".as_slice())
        );
        let notes = restored.get(&notes_id).unwrap();
        assert!(notes.objects.is_empty());
        assert_eq!(
            notes.recording_notes.as_deref(),
            Some("First line\nSecond line")
        );
        let recovered = restored.shared_entries();
        drop(restored);
        let reopened = Library::open_with_keychain(dir.path(), &safe, true)?;
        assert_eq!(reopened.shared_entries(), recovered);
    }
    Ok(())
}

#[test]
fn invalid_recovery_update_leaves_other_drafts_and_mirrors_untouched() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    let mut first = Entry::new("meeting", "Notes");
    first.id = "00000000-0000-4000-8000-000000000001".into();
    first.recording_notes = Some("Saved note".into());
    let id = first.id.clone();
    lib.put(first)?;
    let mut last = Entry::new("meeting", "Import");
    last.id = "00000000-0000-4000-8000-000000000002".into();
    last.status = "importing".into();
    last.updated_at = 9_007_199_254_740_991;
    lib.put(last)?;
    drop(lib);

    let metadata = root.join(format!("{id}.json"));
    let before = fs::read(&metadata)?;
    assert!(matches!(
        Library::open_writable(root),
        Err(Error::InvalidEntry)
    ));
    assert_eq!(fs::read(metadata)?, before);
    assert!(!root.join(id).join("transcript.txt").exists());
    Ok(())
}

#[test]
fn invalid_updates_leave_disk_unchanged_and_deletion_keeps_personal_files() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut lib = Library::open_writable(root)?;
    let mut entry = Entry::new("note", "Review");
    let id = entry.id.clone();
    entry.status = "ready".into();
    entry.objects = vec![json!({"id":"t","type":"task","title":"Review","at":0})];
    let path = root.join(&id);
    fs::create_dir(&path)?;
    fs::write(path.join("transcript.txt"), b"personal")?;
    lib.put(entry)?;
    assert!(lib.transcript_error());
    let file = root.join(format!("{id}.json"));
    let before = fs::read(&file)?;
    assert!(
        lib.update(&id, json!({"description":"🌈".repeat(141)}))
            .is_err()
    );
    assert!(
        lib.update(
            &id,
            json!({"tracks":[{"name":"../foo","channel":"mic","samples":480000,"start":1}]})
        )
        .is_err()
    );
    assert!(lib.write_audio("../", "mic-000000.flac", b"audio").is_err());
    assert_eq!(fs::read(&file)?, before);
    lib.update(&id, json!({"objects":[]}))?;
    lib.remove(&id)?;
    let tombstone: Value = serde_json::from_slice(&fs::read(&file)?)?;
    assert_eq!(tombstone["syncDeletedObjects"][0]["object"]["id"], "t");
    assert_eq!(tombstone["deleted"], true);
    assert_eq!(fs::read(path.join("transcript.txt"))?, b"personal");
    assert!(Library::open(root)?.entries().is_empty());
    Ok(())
}

#[test]
fn markdown_attachment_publishes_new_id_and_bom_crlf_only_after_success() -> Result<()> {
    let dir = tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    let entry = Entry::new("note", "file");
    let id = entry.id.clone();
    lib.put(entry)?;
    let fid = Uuid::new_v4().to_string();
    let bytes = "\u{feff}title\r\n".as_bytes();
    lib.add_attachment(&id, &fid, bytes, None)?;
    lib.update(
        &id,
        json!({"status":"ready","objects":[{"id":"f","title":"Folder","type":"file","at":0,
        "file":{"id":fid,"name":"file.md","size":bytes.len(),"mime":"text/markdown"}}]}),
    )?;
    let old = lib.read_markdown_attachment(&id, &fid)?;
    assert!(matches!(
        lib.save_markdown_attachment(&id, &fid, old.revision + 1, "new"),
        Err(Error::Changed)
    ));
    assert_eq!(lib.attachment(&id, &fid, false)?.unwrap(), bytes);
    lib.save_markdown_attachment(&id, &fid, old.revision, "new\n")?;
    let next = lib.get(&id).unwrap().objects[0]["file"]["id"]
        .as_str()
        .unwrap();
    assert_ne!(next, fid);
    assert_eq!(
        lib.read_markdown_attachment(&id, next)?.text,
        "\u{feff}new\r\n"
    );
    assert!(
        !dir.path()
            .join(id)
            .join(format!("attachment-{fid}.bin"))
            .exists()
    );
    Ok(())
}

#[test]
fn settings_patch_preserves_unrelated_keys_and_external_conversion_blocks_writes() -> Result<()> {
    let dir = tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    lib.update_settings(json!({"keys":{"example":"synthetic"},"future":{"k":true}}))?;
    lib.update_settings(json!({"keys":{"another":"second"}}))?;
    fs::write(dir.path().join(".resona-convert"), "[]")?;
    assert!(matches!(
        lib.update_settings(json!({"uiLanguage":"ru"})),
        Err(Error::Changed)
    ));
    assert!(Library::open(dir.path()).is_err());
    let settings: Value = serde_json::from_slice(&fs::read(dir.path().join("settings.json"))?)?;
    assert_eq!(
        settings["keys"],
        json!({"example":"synthetic","another":"second"})
    );
    assert_eq!(settings["future"]["k"], true);
    assert!(settings.get("uiLanguage").is_none());
    Ok(())
}
