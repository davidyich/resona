use super::*;
use std::fs;
use tempfile::tempdir;

fn recording(name: &str, objects: Vec<Value>) -> Entry {
    let mut e = Entry::new("meeting", name);
    e.status = "ready".into();
    e.objects = objects;
    e
}
fn item(id: &str, title: &str) -> Value {
    json!({"id":id,"type":"project","title":title,"at":0})
}

#[test]
fn failed_second_entry_rolls_back_the_batch_without_tombstones_and_allows_retry() -> Result<()> {
    let temp = tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    lib.update_settings(json!({"showObjects":true,"markdownObjects":true}))?;
    let existing = lib.create_object(item("existing", "Keep this object"))?;
    let existing_path = lib.storage.path(&existing);
    let original = fs::read(&existing_path)?;
    let revision = lib.revision();
    let first = lib.object_entry(item("one", "New object"))?;
    let mut second = Entry::new("note", "New note");
    second.status = "ready".into();
    second.notes = "Contents of the new note".into();
    let staged = lib.storage.path(&first.id);
    let collision = lib.storage.path(&second.id);
    let batch = vec![first.clone(), second.clone()];
    fs::write(&collision, b"another writer")?;
    assert!(matches!(
        lib.put_new_entries(batch.clone()),
        Err(Error::Changed)
    ));
    assert_eq!(fs::read(&collision)?, b"another writer");
    assert_eq!(fs::read(&existing_path)?, original);
    assert!(!staged.exists() && lib.entries().len() == 1 && lib.deleted.is_empty());
    let transcript = temp.path().join(&second.id).join("transcript.txt");
    assert!(!transcript.exists());
    assert_eq!(lib.revision(), revision);

    fs::remove_file(collision)?;
    let reopened = Library::open(temp.path())?;
    assert!(reopened.get(&first.id).is_none() && reopened.get(&second.id).is_none());
    assert!(reopened.deleted.is_empty());
    lib.put_new_entries(batch.clone())?;
    assert_eq!(lib.revision(), revision + 1);
    assert!(matches!(lib.put_new_entries(batch), Err(Error::Changed)));
    assert_eq!(lib.revision(), revision + 1);
    let reopened = Library::open(temp.path())?;
    assert_eq!(reopened.get(&first.id), Some(&first));
    assert_eq!(reopened.get(&second.id), Some(&second));
    assert_eq!(reopened.entries().len(), 3);
    assert_eq!(
        fs::read_to_string(transcript)?,
        second.readable_transcript()
    );
    assert_eq!(fs::read(existing_path)?, original);
    Ok(())
}

#[test]
fn rejected_task_write_does_not_save_people_or_unlink_other_entries() -> Result<()> {
    let pairs = [UnlinkRelation {
        source_id: "task".into(),
        target_id: "project".into(),
    }];
    for (append, pairs) in [(true, &[][..]), (false, &[][..]), (false, pairs.as_slice())] {
        let temp = tempdir()?;
        let mut lib = Library::open_writable(temp.path())?;
        lib.update_settings(json!({"showObjects":true,"showTasks":true}))?;
        let original = json!({"id":"task","type":"task","title":"Before","at":0});
        let sibling = item("sibling", "Recording object");
        let mut project = item("project", "Project");
        project["related"] = json!(["task"]);
        let peer = recording("Peer", vec![project]);
        lib.put(peer.clone())?;
        let id = if append {
            let source = recording("Source", vec![sibling.clone()]);
            let id = source.id.clone();
            lib.put(source)?;
            id
        } else {
            lib.create_object(original.clone())?
        };
        let source = lib.get(&id).unwrap().clone();
        let revision = lib.revision();
        let path = lib.storage.path(&id);
        let before = fs::read(&path)?;
        let mut external = serde_json::to_value(&source)?;
        external["title"] = "Other writer".into();
        let external = serde_json::to_vec(&external)?;
        fs::write(&path, &external)?;

        let mut task = original;
        task["title"] = "After".into();
        task["assignee"] = "Anna".into();
        task["related"] = json!(["anna"]);
        let drafts = [json!({"id":"anna","type":"person","title":"Anna","at":0})];
        let save = |lib: &mut Library| {
            if append {
                lib.add_recording_object_with_related(
                    &id,
                    source.updated_at,
                    None,
                    task.clone(),
                    &drafts,
                )
            } else {
                lib.save_object_with_related(
                    &id,
                    source.updated_at,
                    task.clone(),
                    pairs,
                    &HashSet::new(),
                    &drafts,
                )
            }
        };
        assert!(matches!(save(&mut lib), Err(Error::Changed)));
        assert_eq!(lib.revision(), revision);
        assert_eq!(lib.get(&id), Some(&source));
        assert_eq!(fs::read(&path)?, external);
        let reopened = Library::open(temp.path())?;
        assert_eq!(reopened.entries().len(), 2);
        assert_eq!(reopened.get(&peer.id), Some(&peer));
        assert!(reopened.deleted.is_empty());

        fs::write(path, before)?;
        save(&mut lib)?;
        assert_eq!(lib.revision(), revision + 2 + u64::from(!pairs.is_empty()));
        let reopened = Library::open(temp.path())?;
        let saved = reopened.get(&id).unwrap();
        assert!(saved.updated_at > source.updated_at);
        assert_eq!(saved.objects.last(), Some(&task));
        if append {
            assert_eq!(saved.objects[0], sibling);
            assert_eq!(saved.title, source.title);
        } else {
            assert_eq!(saved.title, "After");
        }
        assert_eq!(
            reopened.get(&peer.id).unwrap().objects[0]["related"],
            if pairs.is_empty() {
                json!(["task"])
            } else {
                json!([])
            }
        );
        assert_eq!(reopened.entries().len(), 3);
        assert!(reopened.entries().iter().any(|e| e.objects == drafts));
    }
    Ok(())
}

#[test]
fn rename_merge_and_rollback_preserve_links_suggestions_and_recipe_filters() -> Result<()> {
    let temp = tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let none = HashSet::new();
    let save = json!({"kind":"save","name":" Companies ","description":"Customer organizations","color":"pink","icon":"Building2"});
    lib.change_topic_type(&save, 0, &none)?;
    assert!(lib.change_topic_type(&save, 0, &none).is_err());
    lib.update_settings(json!({"showObjects":true,"recipes":[{"types":["custom:companies"],"repeat":"weekly"}],"excludedAnalysisTypes":["person","custom:companies"]}))?;
    let mut project = item("first", "Atlas");
    project["type"] = "custom".into();
    project["customType"] = "Companies".into();
    project["related"] = json!(["anna"]);
    let mut entry = recording(
        "Planning",
        vec![
            project.clone(),
            json!({"id":"anna","type":"person","title":"Anna","at":7}),
        ],
    );
    let id = entry.id.clone();
    project["id"] = "pending".into();
    entry.extra.insert("suggestions".into(), json!([project]));
    lib.put(entry)?;
    let owner = lib.create_object(item("second", "Atlas"))?;
    let rename = json!({"kind":"save","source":"custom:companies","name":"Clients","icon":"Users","color":"green"});
    let plan = plan_type_change(&lib, &rename)?;
    assert_eq!(plan.changes.len(), 1);
    assert_eq!(plan.styles[0]["description"], "Customer organizations");
    assert!(
        lib.change_topic_type(&rename, lib.revision() - 1, &none)
            .is_err()
    );
    assert!(
        lib.change_topic_type(&rename, lib.revision(), &HashSet::from([id.clone()]))
            .is_err()
    );
    let path = temp.path().join("settings.json");
    let prefs = fs::read(&path)?;
    fs::write(&path, "{}")?;
    assert!(matches!(
        lib.change_topic_type(&rename, lib.revision(), &none),
        Err(Error::Changed)
    ));
    fs::write(&path, prefs)?;
    assert_eq!(
        Library::open(temp.path())?.get(&id).unwrap().objects[0]["customType"],
        "Companies"
    );
    lib.change_topic_type(&rename, lib.revision(), &none)?;
    assert_eq!(
        lib.settings()["recipes"][0]["types"],
        json!(["custom:clients"])
    );
    assert_eq!(
        lib.settings()["excludedAnalysisTypes"],
        json!(["person", "custom:clients"])
    );
    for key in ["task", "file", "link", "custom:missing"] {
        assert!(
            plan_type_change(
                &lib,
                &json!({"kind":"merge","source":"custom:clients","target":key})
            )
            .is_err()
        )
    }
    lib.change_topic_type(
        &json!({"kind":"merge","source":"custom:clients","target":"project"}),
        lib.revision(),
        &none,
    )?;
    let lib = Library::open(temp.path())?;
    assert_eq!(lib.settings()["recipes"][0]["types"], json!(["project"]));
    assert_eq!(lib.settings()["excludedAnalysisTypes"], json!(["person"]));
    assert_eq!(
        lib.get(&id).unwrap().extra["suggestions"][0]["type"],
        "project"
    );
    let all = groups(&lib);
    let merged = all.iter().find(|g| g.primary.entry.id == owner).unwrap();
    assert_eq!(merged.occurrences.len(), 2);
    assert_eq!(merged.links.len(), 1);
    Ok(())
}

#[test]
fn removing_a_used_type_requires_a_choice_and_rolls_back_all_records() -> Result<()> {
    let temp = tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    let none = HashSet::new();
    lib.update_settings(json!({"showObjects":true,"recipes":[{"types":["custom:team"],"repeat":"weekly"}],"excludedAnalysisTypes":["custom:team"]}))?;
    lib.change_topic_type(&json!({"kind":"save","name":"Team","description":"Departments","color":"green","icon":"Users"}), lib.revision(), &none)?;
    let team = |id| json!({"id":id,"type":"custom","customType":"Team","title":"Marketing","at":0});
    let standalone = lib.create_object(team("first"))?;
    let mut entry = recording("Planning", vec![team("second"), item("other", "Keep me")]);
    entry.notes = "Visit [Marketing](#resona-object-first)".into();
    entry.extra.insert(
        "suggestions".into(),
        json!([team("pending"), item("keep", "Keep")]),
    );
    let id = entry.id.clone();
    lib.put(entry.clone())?;
    let mut peer = item("peer", "Roadmap");
    peer["related"] = json!(["first", "second", "other"]);
    let owner = lib.create_object(peer)?;
    let mut change = json!({"kind":"remove","source":"custom:team"});
    let rev = lib.revision();
    assert!(matches!(
        lib.change_topic_type(&change, rev, &none),
        Err(Error::InvalidEntry)
    ));
    change["deleteObjects"] = true.into();
    assert!(matches!(
        lib.change_topic_type(&change, rev - 1, &none),
        Err(Error::Changed)
    ));
    for busy in [&standalone, &id, &owner] {
        assert!(matches!(
            lib.change_topic_type(&change, rev, &HashSet::from([busy.clone()])),
            Err(Error::Changed)
        ));
    }
    assert!(
        plan_type_change(
            &lib,
            &json!({"kind":"remove","source":"project","deleteObjects":true})
        )
        .is_err()
    );
    let path = temp.path().join("settings.json");
    let prefs = fs::read(&path)?;
    fs::write(&path, "{}")?;
    assert!(matches!(
        lib.change_topic_type(&change, rev, &none),
        Err(Error::Changed)
    ));
    fs::write(&path, prefs)?;
    let before = Library::open(temp.path())?;
    assert_eq!(before.get(&id), Some(&entry));
    assert!(before.get(&standalone).is_some() && before.deleted.is_empty());
    assert_eq!(
        before.get(&owner).unwrap().objects[0]["related"],
        json!(["first", "second", "other"])
    );
    lib.change_topic_type(&change, rev, &none)?;
    let reopened = Library::open(temp.path())?;
    assert!(reopened.get(&standalone).is_none());
    assert_eq!(
        reopened.deleted[&standalone]["syncDeletedObjects"][0]["object"]["id"],
        "first"
    );
    let kept = reopened.get(&id).unwrap();
    assert_eq!(kept.notes, "Visit Marketing");
    assert_eq!(kept.objects, vec![item("other", "Keep me")]);
    assert_eq!(kept.extra["suggestions"], json!([item("keep", "Keep")]));
    assert_eq!(
        kept.extra["syncDeletedObjects"][0]["object"]["id"],
        "second"
    );
    assert_eq!(
        reopened.get(&owner).unwrap().objects[0]["related"],
        json!(["other"])
    );
    assert_eq!(reopened.settings()["recipes"][0]["repeat"], "manual");
    assert_eq!(reopened.settings()["excludedAnalysisTypes"], json!([]));
    assert!(
        !type_catalog(&reopened)
            .iter()
            .any(|t| t.key == "custom:team")
    );
    Ok(())
}

#[test]
fn matching_alias_preserves_evidence_partial_reviews_and_original_media() -> Result<()> {
    let temp = tempdir()?;
    let mut lib = Library::open_writable(temp.path())?;
    lib.update_settings(json!({"showObjects":true,"objectMode":"review"}))?;
    let mut project = item("atlas", "Atlas");
    project["aliases"] = json!(["Project A"]);
    let owner = lib.create_object(project)?;
    let mut e = recording("Review", vec![]);
    let mut a = item("alias", "  Project  Ａ ");
    a["related"] = json!(["new"]);
    a["evidence"] = json!([{"at":123,"channel":"mic","quote":"Project A"}]);
    let mut b = item("canonical", "Atlas");
    b["noteQuote"] = "Discuss Atlas".into();
    let mut c = item("new", "Design");
    c["type"] = "term".into();
    c["related"] = json!(["canonical"]);
    let incoming = new_suggestions(&[a, b, c], &lib.entries(), lib.settings(), Some(&e));
    assert_eq!(incoming.len(), 2);
    assert_eq!(incoming[0]["existingId"], "atlas");
    e.extra.insert("suggestions".into(), incoming.into());
    let id = e.id.clone();
    let rev = e.updated_at;
    lib.put(e)?;
    lib.write_audio(&id, "mic-000003.flac", b"clip")?;
    lib.review_objects(&id, rev, &["alias"], &[])?;
    let e = lib.get(&id).unwrap();
    assert!(e.objects.is_empty());
    assert_eq!(e.extra["objectLinks"][0]["noteQuote"], "Discuss Atlas");
    assert_eq!(e.extra["suggestions"][0]["related"], json!(["atlas"]));
    lib.review_objects(&id, e.updated_at, &["new"], &[])?;
    let all = groups(&lib);
    let group = all.iter().find(|g| g.primary.entry.id == owner).unwrap();
    assert_eq!(
        group.occurrences[1].to_topic()["evidence"][0]["quote"],
        "Project A"
    );
    let key = group.key.clone();
    let target = group.links[0].clone();
    assert!(lib.connect_objects(&key, &key).is_err());
    assert!(lib.connect_objects(&key, &target).is_err());
    lib.link_object(&id, lib.get(&id).unwrap().updated_at, "atlas", false)?;
    assert!(lib.link_object(&id, rev, "atlas", true).is_err());
    lib.remove_object(&id, lib.get(&id).unwrap().updated_at, "new")?;
    assert_eq!(lib.read_audio(&id, "mic-000003.flac")?, b"clip");
    assert!(lib.get(&owner).is_some());
    Ok(())
}
