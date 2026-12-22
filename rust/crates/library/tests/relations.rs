mod support;

use resona_library::{
    Entry, Error, Library, Result,
    objects::{
        RelationEdit, UnlinkRelation, groups, object_mention_ids, topic_key, unlink_object_mentions,
    },
    valid_recording_mentions,
};
use serde_json::{Value, json};
use std::{collections::HashSet, fs, path::Path, process::Command};

fn reference(action: &str, root: &Path) {
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/relations.mjs", action])
        .arg(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn pair() -> UnlinkRelation {
    UnlinkRelation {
        source_id: "b".into(),
        target_id: "a".into(),
    }
}
fn graph(lib: &Library) -> Value {
    Value::Array(
        groups(lib)
            .into_iter()
            .map(|g| json!({"key":g.key,"owner":g.primary.entry.id,"links":g.links}))
            .collect(),
    )
}

#[test]
#[ignore = "Runs the B2 TypeScript vault via Node and tsx"]
fn b2_unlinks_in_both_directions_and_syncs_native_deletions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let local = root.join("fixture");
    let read =
        |name: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(root.join(name))?)?) };
    reference("create", root);
    for case in read("markdown")?.as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let ids = object_mention_ids(text);
        assert_eq!(json!(ids), case["ids"], "{text}");
        assert_eq!(
            unlink_object_mentions(text, &ids.into_iter().collect()),
            case["plain"],
            "{text}"
        );
    }
    for case in read("marks")?.as_array().unwrap() {
        assert_eq!(
            valid_recording_mentions(case["value"].as_str().unwrap(), &case["marks"]),
            case["valid"],
            "{case}"
        );
    }
    const A: &str = "01234567-aaaa-4bbb-accc-abcdef012341";
    const B: &str = "01234567-aaaa-4bbb-accc-abcdef012342";
    const DUP: &str = "01234567-aaaa-4bbb-accc-abcdef012343";
    let mut lib = Library::open_writable(&local)?;
    let initial = read("initial")?;
    assert_eq!(graph(&lib), initial);
    let revision = lib.revision();
    let prior = lib.get(B).unwrap().updated_at;
    let mut topic = lib.get(B).unwrap().objects[0].clone();
    topic["title"] = "Ben revised".into();
    let edit = |revision| {
        Some(RelationEdit::Update {
            id: B,
            revision,
            patch: json!({"objects":[topic]}),
            new_types: &[],
        })
    };
    let idle = HashSet::new();
    assert!(matches!(
        lib.unlink_relations(&[pair()], &HashSet::from([DUP.into()]), edit(prior)),
        Err(Error::Changed)
    ));
    assert!(matches!(
        lib.unlink_relations(&[pair()], &idle, edit(prior - 1)),
        Err(Error::Changed)
    ));
    assert_eq!(lib.revision(), revision);
    assert_eq!(graph(&Library::open(&local)?), initial);
    lib.unlink_relations(&[pair()], &idle, edit(prior))?;
    assert_eq!(lib.revision(), revision + 3);
    assert_eq!(graph(&lib), read("unlinked")?);
    assert_eq!(
        lib.get(B).unwrap().extra["syncDeletedObjects"][0]["object"]["id"],
        "spare"
    );
    assert_eq!(
        lib.get(DUP).unwrap().extra["objectLinks"][0]["related"],
        json!([])
    );
    assert!(lib.get(B).unwrap().notes.contains("#resona-object-a"));
    drop(lib);
    reference("relink", root);
    let mut lib = Library::open_writable(&local)?;
    assert_eq!(graph(&lib), read("implicit")?);
    let revision = lib.get(A).unwrap().updated_at;
    lib.remove_object_checked(A, revision, "a", &idle)?;
    assert_eq!(graph(&lib), read("removed")?);
    let source = lib.get(B).unwrap();
    assert_eq!(
        source.recording_notes.as_deref(),
        Some("😀 Anna and @Ben @Note")
    );
    assert_eq!(source.extra["recordingMentions"][0]["from"], 12);
    assert_eq!(source.extra["extension"]["keep"], 17);
    assert_eq!(
        source.objects[0]["description"],
        "Anna\n\n[target]: #resona-object-a"
    );
    assert_eq!(
        lib.get(DUP).unwrap().extra["objectLinks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(!lib.transcript_error());
    drop(lib);
    reference("verify", root);
    Ok(())
}

fn record(id: &str, title: &str) -> Entry {
    let mut entry = Entry::new("note", title);
    entry.status = "ready".into();
    entry.extra.insert("objectRecord".into(), true.into());
    entry.objects = vec![json!({"id":id,"type":"person","title":title,"at":0})];
    entry
}

#[test]
fn encrypted_batch_rolls_back_siblings_when_origin_changes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let password = lib.library_password()?;
    lib.enable_encryption(&support::TestKeychain, Some(&password))?;
    let mut a = record("a", "A");
    let b = record("b", "B");
    a.objects[0]["description"] = "Before [@B](#resona-object-b)".into();
    lib.put(a.clone())?;
    lib.put(b.clone())?;
    let mut other = Library::open_writable_with_password(temp.path(), &password)?;
    other.update(&b.id, json!({"title":"Other writer"}))?;
    let revision = lib.revision();
    let edit = RelationEdit::Update {
        id: &b.id,
        revision: b.updated_at,
        patch: json!({"title":"Stale edit"}),
        new_types: &[],
    };
    assert!(matches!(
        lib.unlink_relations(&[pair()], &HashSet::new(), Some(edit)),
        Err(Error::Changed)
    ));
    assert_eq!(lib.revision(), revision);
    let restored = Library::open_with_password(temp.path(), &password)?;
    assert_eq!(restored.get(&a.id).unwrap().objects, a.objects);
    assert_eq!(restored.get(&a.id).unwrap().updated_at, a.updated_at);
    assert_eq!(restored.get(&b.id).unwrap().title, "Other writer");
    Ok(())
}

#[test]
fn drag_connect_and_hidden_group_unlink_check_all_affected_records() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    lib.update_settings(json!({"showObjects":true}))?;
    let a = record("a", "One");
    let b = record("b", "Two");
    let first = topic_key(&a.objects[0]);
    let second = topic_key(&b.objects[0]);
    lib.put(a.clone())?;
    lib.put(b.clone())?;
    let idle = HashSet::new();
    let analyzing = HashSet::from([a.id.clone()]);
    assert!(matches!(
        lib.connect_objects_checked(&first, &second, &analyzing),
        Err(Error::Changed)
    ));
    lib.connect_objects_checked(&first, &second, &idle)?;
    let topic = &lib.get(&a.id).unwrap().objects[0];
    assert_eq!(topic["related"], json!(["b"]));
    assert_eq!(topic["origin"], "manual");
    assert!(lib.connect_objects(&second, &first).is_err());
    lib.update_settings(json!({"showObjects":false}))?;
    assert!(groups(&lib).is_empty());
    let rev = lib.revision();
    assert!(matches!(
        lib.unlink_relations(&vec![pair(); 129], &idle, None),
        Err(Error::InvalidEntry)
    ));
    assert!(matches!(
        lib.unlink_relations(&[pair()], &analyzing, None),
        Err(Error::Changed)
    ));
    assert_eq!(lib.revision(), rev);
    for status in ["recording", "processing", "importing"] {
        lib.update(&a.id, json!({"status":status}))?;
        assert!(matches!(
            lib.unlink_relations(&[pair()], &idle, None),
            Err(Error::Changed)
        ));
    }
    lib.update(&a.id, json!({"status":"ready"}))?;
    lib.unlink_relations(&vec![pair(); 128], &idle, None)?;
    assert_eq!(lib.get(&a.id).unwrap().objects[0]["related"], json!([]));
    let rev = lib.revision();
    lib.unlink_relations(&[pair()], &idle, None)?;
    assert_eq!(lib.revision(), rev);
    lib.update_settings(json!({"showObjects":true}))?;
    let mut obj = b.objects[0].clone();
    obj["description"] = "[@One](#resona-object-a)".into();
    lib.save_object(&b.id, b.updated_at, obj)?;
    assert!(groups(&lib).iter().all(|g| g.links.len() == 1));
    assert!(lib.connect_objects(&first, &second).is_err());
    lib.save_object(
        &b.id,
        lib.get(&b.id).unwrap().updated_at,
        b.objects[0].clone(),
    )?;
    assert!(groups(&lib).iter().all(|g| g.links.is_empty()));
    Ok(())
}

#[test]
fn conflict_owner_preserves_notes_until_last_occurrence_disappears() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let a = record("a", "A");
    let mut copy = record("a", "A copy");
    copy.extra
        .insert("syncConflictOf".into(), a.id.clone().into());
    let mut e = Entry::new("meeting", "Caller");
    e.status = "ready".into();
    e.notes = "[@A](#resona-object-a) and [@Note](#resona-entry-1)".into();
    e.recording_notes = Some("😀 @A @A A @Keep".into());
    e.extra.insert(
        "recordingMentions".into(),
        json!([
            {"from":3,"to":5,"href":"#resona-object-a"},
            {"from":6,"to":8,"href":"#resona-object-a"},
            {"from":9,"to":10,"href":"#resona-object-a"},
            {"from":11,"to":16,"href":"#resona-entry-1"}
        ]),
    );
    lib.put(a.clone())?;
    lib.put(copy.clone())?;
    lib.put(e.clone())?;
    lib.remove_object(&a.id, a.updated_at, "a")?;
    assert_eq!(lib.get(&e.id).unwrap().updated_at, e.updated_at);
    assert_eq!(lib.get(&e.id).unwrap().notes, e.notes);
    assert!(matches!(
        lib.remove_object_checked(
            &copy.id,
            copy.updated_at,
            "a",
            &HashSet::from([e.id.clone()])
        ),
        Err(Error::Changed)
    ));
    assert!(lib.get(&copy.id).is_some());
    lib.remove_object(&copy.id, copy.updated_at, "a")?;
    let live = lib.get(&e.id).unwrap();
    assert_eq!(live.notes, "A and [@Note](#resona-entry-1)");
    assert_eq!(live.recording_notes.as_deref(), Some("😀 A A A @Keep"));
    assert_eq!(
        live.extra["recordingMentions"],
        json!([{"from":9,"to":14,"href":"#resona-entry-1"}])
    );
    let transcript = temp.path().join(&e.id).join("transcript.txt");
    assert_eq!(fs::read_to_string(transcript)?, live.readable_transcript());
    let rev = lib.revision();
    assert!(
        lib.update(&e.id, json!({"recordingNotes":"No marks"}))
            .is_err()
    );
    assert!(
        lib.update(&e.id, json!({"recordingMentions":null}))
            .is_err()
    );
    assert_eq!(lib.revision(), rev);
    lib.update(
        &e.id,
        json!({"recordingNotes":"No marks","recordingMentions":null}),
    )?;
    let loaded = Library::open(temp.path())?;
    assert!(
        !loaded
            .get(&e.id)
            .unwrap()
            .extra
            .contains_key("recordingMentions")
    );
    Ok(())
}

#[test]
fn unlink_and_new_custom_type_save_or_fail_together() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let mut a = record("a", "One");
    a.objects[0]["related"] = json!(["b"]);
    let b = record("b", "Two");
    lib.put(a.clone())?;
    lib.put(b.clone())?;
    let edit = |new_types| {
        Some(RelationEdit::Update {
            id: &b.id,
            revision: b.updated_at,
            patch: json!({"objects":[{"id":"b","type":"custom","customType":"Client","title":"Two","at":0}]}),
            new_types,
        })
    };
    let bad = [json!({"name":"Other","description":"No such type on this record."})];
    let good = [json!({"name":"Client","description":"A client of this project."})];
    let rev = lib.revision();
    assert!(
        lib.unlink_relations(&[pair()], &HashSet::new(), edit(&bad))
            .is_err()
    );
    assert_eq!(lib.revision(), rev);
    assert_eq!(lib.get(&a.id).unwrap().objects, a.objects);
    lib.unlink_relations(&[pair()], &HashSet::new(), edit(&good))?;
    let loaded = Library::open(temp.path())?;
    assert_eq!(loaded.get(&a.id).unwrap().objects[0]["related"], json!([]));
    assert_eq!(
        loaded.get(&b.id).unwrap().objects[0]["customType"],
        "Client"
    );
    assert_eq!(loaded.settings()["topicStyles"][0]["key"], "custom:client");
    Ok(())
}

#[test]
#[cfg(feature = "test-channel")]
fn preview_rolls_back_first_overlay_write_and_never_mutates_source() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let stable = temp.path().join("stable");
    let test = temp.path().join("test");
    fs::create_dir(&stable)?;
    fs::create_dir(&test)?;
    let root = stable.join("vault");
    let mut source = Library::open_writable(&root)?;
    source.remember_location(&stable)?;
    source.update_settings(json!({"showObjects":true}))?;
    let mut a = record("a", "One");
    a.objects[0]["description"] = "See [@Two](#resona-object-b)".into();
    let b = record("b", "Two");
    source.put(a.clone())?;
    source.put(b.clone())?;
    source.enable_encryption(&support::TestKeychain, None)?;
    let original = source
        .managed_files()?
        .into_iter()
        .map(|name| Ok((name.clone(), fs::read(root.join(name))?)))
        .collect::<Result<Vec<_>>>()?;
    let open = || Library::preview_with_keychain(&root, &test, &support::TestKeychain);
    let mut preview = open()?;
    let mut concurrent = open()?;
    concurrent.update(&b.id, json!({"title":"Other edit"}))?;
    let before = concurrent.managed_files()?;
    assert!(matches!(
        preview.remove_object(&b.id, b.updated_at, "b"),
        Err(Error::Changed)
    ));
    let mut after = open()?;
    assert_eq!(after.managed_files()?, before);
    assert_eq!(after.get(&a.id).unwrap().objects, a.objects);
    let revision = after.get(&b.id).unwrap().updated_at;
    after.remove_object(&b.id, revision, "b")?;
    let edited = open()?;
    assert!(edited.get(&b.id).is_none());
    assert_eq!(
        edited.get(&a.id).unwrap().objects[0]["description"],
        "See Two"
    );
    for (name, bytes) in original {
        assert_eq!(fs::read(root.join(name))?, bytes);
    }
    Ok(())
}
