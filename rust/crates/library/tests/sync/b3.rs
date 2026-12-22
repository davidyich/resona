//! B3 ↔ Rust interleaving against one temporary Cloudflare v1 object store.
use super::*;
use resona_library::{
    crypto::{Envelope, Kind},
    objects::{RelationEdit, UnlinkRelation, groups},
    valid_recording_mentions,
};
use std::path::Path;
const B: &str = "01234567-aaaa-4bbb-accc-abcdef012342";
const C: &str = "01234567-aaaa-4bbb-accc-abcdef012343";
const D: &str = "01234567-aaaa-4bbb-accc-abcdef012344";
const FILE: &str = "01234567-aaaa-4bbb-accc-abcdef012345";
const PASS: &str = "Только B3 🔐";

fn read(root: &Path, name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(root.join(name))?)?)
}

fn original(root: &Path, remote: &mut Remote, action: &str, encrypted: bool) -> Result<()> {
    let blobs = root.join("blobs");
    if let Some(head) = &remote.manifest {
        for (sha, data) in &remote.blobs {
            if !blobs.join(sha).exists() {
                fs::write(blobs.join(sha), data)?;
            }
        }
        fs::write(root.join("head"), head)?;
    }
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/sync/b3.mjs"])
        .arg(root)
        .arg(action)
        .arg(if encrypted { "encrypted" } else { "plain" })
        .output()?;
    assert!(
        output.status.success(),
        "{action}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for path in fs::read_dir(blobs)? {
        let path = path?;
        let sha = path.file_name().to_string_lossy().into_owned();
        if !remote.blobs.contains_key(&sha) {
            assert_eq!(remote.write_blob(&fs::read(path.path())?)?, sha);
        }
    }
    remote.manifest = Some(fs::read_to_string(root.join("head"))?);
    Ok(())
}

#[test]
#[ignore = "Compares the real B3 Vault.store insertion order and unpublished drafts"]
fn b3_live_and_deleted_items_follow_one_order() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("blobs"))?;
    let mut reference = Remote::default();
    original(root, &mut reference, "list", false)?;
    let mut lib = Library::open_writable(root.join("native"))?;
    for item in serde_json::from_value::<Vec<Entry>>(read(root, "pending")?)? {
        lib.put(item)?;
    }
    lib.remove(C)?;
    let mut actual = Remote::default();
    let report = synchronize(&mut lib, &mut actual, options())?;
    let items = |archive: &Remote| -> Result<Value> {
        let head = archive.manifest.as_ref().unwrap();
        let manifest: Value = serde_json::from_slice(&archive.blobs[head])?;
        Ok(manifest["items"].clone())
    };
    assert_eq!(report.pushed, 4);
    assert_eq!(items(&actual)?, items(&reference)?);
    Ok(())
}

#[test]
#[ignore = "Runs the B3 settings adapter through Node and tsx"]
fn settings_filter_matches_b3() -> Result<()> {
    let dir = tempdir()?;
    fs::create_dir(dir.path().join("blobs"))?;
    original(dir.path(), &mut Remote::default(), "seed", false)?;
    for (i, case) in read(dir.path(), "filters")?
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(
            sanitize_settings(&case["input"]),
            case["expected"],
            "filter #{i}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "Runs both clients through the B3 synchronizer on isolated copies"]
fn b3_two_copies_plain_and_encrypted_converge() -> Result<()> {
    for encrypted in [false, true] {
        exchange(encrypted)?;
    }
    Ok(())
}

fn exchange(encrypted: bool) -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let local = root.join("native");
    fs::create_dir(root.join("blobs"))?;
    let mut remote = Remote::default();
    let config = |mode, audio| Options {
        mode,
        audio,
        encrypted,
        passphrase: PASS,
    };
    original(root, &mut remote, "seed", encrypted)?;
    let prefs = read(root, "settings")?;
    remote.identity = Some(prefs["stateKey"].as_str().unwrap().into());
    let mut lib = Library::open_writable(&local)?;
    let first = synchronize(&mut lib, &mut remote, config(Mode::Existing, false))?;
    assert_eq!(
        first,
        Report {
            pulled: 4,
            pushed: 0
        }
    );
    assert_eq!(remote.blobs.len(), 1);
    let sealed = &remote.blobs[remote.manifest.as_ref().unwrap()];
    let envelope = Envelope::open(encrypted, PASS, Some(sealed))?;
    let initial = Manifest::decode(sealed, &envelope)?;
    assert!(initial.items.iter().all(|(_, files)| files.is_empty()));
    assert_eq!(initial.settings.as_ref(), Some(&prefs["expected"]));
    assert_eq!(portable_settings(lib.settings()), prefs["expected"]);
    assert_eq!(
        lib.settings()["excludedAnalysisTypes"],
        prefs["applied"]["excludedAnalysisTypes"]
    );
    for key in [
        "micId",
        "hotkey",
        "meetingKeys",
        "cliEnabled",
        "repo",
        "syncEndpoint",
        "keys",
        "schedules",
    ] {
        assert_eq!(lib.settings()[key], prefs["applied"][key], "{key}");
    }
    let mut links: Vec<_> = groups(&lib)
        .into_iter()
        .map(|g| {
            let mut edges = g.links;
            edges.sort();
            (g.key, edges)
        })
        .collect();
    links.sort();
    assert_eq!(json!(links), read(root, "graph")?);
    assert_eq!(lib.get(B).unwrap().objects[1]["file"]["id"], FILE);
    assert_eq!(lib.attachment(B, FILE, false)?, None);
    assert!(!lib.available(B));
    lib.unlink_relations(
        &[UnlinkRelation {
            source_id: "b".into(),
            target_id: "a".into(),
        }],
        &Default::default(),
        None,
    )?;
    assert_eq!(
        synchronize(&mut lib, &mut remote, config(Mode::Normal, false))?.pushed,
        2
    );
    original(root, &mut remote, "edit", encrypted)?;
    let latest = Manifest::decode(&remote.blobs[remote.manifest.as_ref().unwrap()], &envelope)?;
    let sha = &latest.items.iter().find(|(e, _)| e["id"] == B).unwrap().1[0].2;
    let audio = remote.blobs.remove(sha).unwrap();
    let prior = lib.revision();
    assert!(matches!(
        synchronize(&mut lib, &mut remote, config(Mode::Normal, true)),
        Err(Error::NotFound)
    ));
    assert_eq!(lib.revision(), prior);
    assert_eq!(lib.get(B).unwrap().title, "Ben source");
    assert!(!lib.available(B));
    remote.blobs.insert(sha.clone(), audio);

    // Independent local changes since the last common baseline.
    lib.update(
        B,
        json!({"title":"Native edit","recordingNotes":"😀 @Ben",
        "recordingMentions":[{"from":3,"to":7,"href":"#resona-object-b"}]}),
    )?;
    lib.update(D, json!({"title":"Edited while deleted"}))?;
    lib.unlink_relations(
        &[],
        &Default::default(),
        Some(RelationEdit::Remove {
            id: C,
            revision: lib.get(C).unwrap().updated_at,
        }),
    )?;
    lib.update_settings(
        json!({"theme":"light","accent":"orange","models":{"deepseek":"from-native"},
        "vocabulary":[{"term":"Native","aliases":["losing list"]}]}),
    )?;
    drop(lib);
    original(root, &mut remote, "candidate", encrypted)?;
    let mut lib = Library::open_writable(&local)?;
    let pending = SyncSnapshot::capture(&lib)?.transfer(&mut remote, config(Mode::Normal, true))?;
    lib.update_settings(json!({"analysisPrompt":"Typed during transfer","micId":"LOCAL-new"}))?;
    let report = pending.commit(&mut lib)?;
    assert_eq!(
        json!({"pushed":report.pushed,"pulled":report.pulled}),
        read(root, "report")?
    );
    let raw = envelope.unpack(
        &remote.blobs[remote.manifest.as_ref().unwrap()],
        Kind::Manifest,
    )?;
    assert_eq!(
        std::str::from_utf8(&raw).unwrap(),
        fs::read_to_string(root.join("expected"))?
    );
    let merged: Value = serde_json::from_slice(&raw)?;
    assert_eq!(merged["objectArchive"].as_array().unwrap().len(), 2);
    assert!(!merged.to_string().contains("LOCAL-"));
    assert_eq!(merged["settings"]["analysisPrompt"], "From the archive");
    assert_eq!(read(root, "after-race")?, portable_settings(lib.settings()));
    let settings = lib.settings();
    assert_eq!(settings["analysisPrompt"], "Typed during transfer");
    assert_eq!(settings["micId"], "LOCAL-new");
    assert_eq!(settings["models"]["openai"], "from-reference");
    assert_eq!(settings["models"]["deepseek"], "from-native");
    assert_eq!(settings["theme"], "dark");
    assert_eq!(settings["accent"], "orange");
    assert_eq!(
        settings["vocabulary"],
        json!([{"term":"Remote","aliases":["whole list"]}])
    );
    assert_eq!(settings["keys"]["openai"], "LOCAL-native");
    assert!(lib.get(C).is_none());
    assert!(lib.get(D).is_none());
    assert!(
        lib.entries()
            .iter()
            .any(|e| e.extra.get("syncConflictOf") == Some(&json!(D))
                && e.title == "Edited while deleted")
    );
    let meetings: Vec<_> = lib
        .entries()
        .into_iter()
        .filter(|e| e.id == B || e.extra.get("syncConflictOf") == Some(&json!(B)))
        .collect();
    assert_eq!(meetings.len(), 2);
    for e in meetings {
        assert_eq!(e.extra["future"]["kept"], true);
        assert_eq!(e.segments[0].extra["wordStarts"], json!([0, 0.42]));
        let marks = &e.extra["recordingMentions"];
        assert!(valid_recording_mentions(
            e.recording_notes.as_deref().unwrap(),
            marks
        ));
        assert_eq!(
            marks.as_array().unwrap().len(),
            if e.title == "Native edit" { 1 } else { 3 }
        );
        assert_eq!(lib.attachment(&e.id, FILE, false)?, None);
        assert_eq!(lib.read_audio(&e.id, NAME)?, vec![23; 6 * 1024 * 1024]);
    }
    lib.write_audio(B, "system-000002.flac", b"Rust second channel")?;
    assert_eq!(
        synchronize(&mut lib, &mut remote, config(Mode::Normal, true))?.pushed,
        1
    );
    drop(lib);
    original(root, &mut remote, "finish", encrypted)?;
    let mut lib = Library::open_writable(&local)?;
    let prior = remote.manifest.clone();
    assert_eq!(
        synchronize(&mut lib, &mut remote, config(Mode::Normal, true))?,
        Report::default()
    );
    assert_eq!(remote.manifest, prior);
    Ok(())
}
