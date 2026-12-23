//! Import of a real, isolated 0.2.5 library written by the pinned acf59cc Vault.
//! The TypeScript helper creates ordinary and protected synthetic profiles; this
//! test imports both, checks the copies before and after switching back, and uses
//! the original 0.2.5 reader to inspect the source and copied libraries.
mod support;
use resona_library::{Entry, Error, ImportSource, Library, Result, library_location, read_marker};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::TestKeychain;
use tempfile::tempdir;
use uuid::Uuid;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .expect("workspace root")
        .to_owned()
}

fn reference(root: &Path, args: &[&str]) {
    let output = Command::new("node")
        .args(["--import", "tsx", "rust/parity/import-025.mjs"])
        .args(args)
        .current_dir(root)
        .output()
        .expect("node and tsx are required for the 0.2.5 fixture");
    assert!(
        output.status.success(),
        "node rust/parity/import-025.mjs {:?} failed\nstdout:\n{}\nstderr:\n{}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("UTF-8 temporary path")
}

fn hash_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn snapshot(root: &Path) -> Result<BTreeMap<String, String>> {
    fn visit(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        let mut items: Vec<_> = fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
        items.sort_by_key(|item| item.file_name());
        for item in items {
            let path = item.path();
            let kind = item.file_type()?;
            if kind.is_dir() {
                visit(root, &path, out)?;
            } else if kind.is_file() {
                let name = path
                    .strip_prefix(root)
                    .map_err(|_| Error::Inconsistent)?
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(name, hash_hex(&fs::read(&path)?));
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    visit(root, root, &mut out)?;
    Ok(out)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

fn assert_no_secrets(root: &Path, secrets: &[String], context: &str) -> Result<()> {
    fn visit(root: &Path, dir: &Path, secrets: &[String], context: &str) -> Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_dir() {
                visit(root, &path, secrets, context)?;
            } else if item.file_type()?.is_file() {
                let bytes = fs::read(&path)?;
                for secret in secrets {
                    assert!(
                        !contains(&bytes, secret.as_bytes()),
                        "{context} contains synthetic secret {secret} in {}",
                        path.strip_prefix(root).unwrap_or(&path).display()
                    );
                }
            }
        }
        Ok(())
    }
    visit(root, root, secrets, context)
}

fn open_read(root: &Path, protected: bool) -> Result<Library> {
    if protected {
        Library::open_with_keychain(root, &TestKeychain, false)
    } else {
        Library::open(root)
    }
}

fn open_writable(root: &Path, protected: bool) -> Result<Library> {
    if protected {
        Library::open_with_keychain(root, &TestKeychain, true)
    } else {
        Library::open_writable(root)
    }
}

fn media_hash<'a>(fixture: &'a Value, id: &str, name: &str) -> &'a str {
    fixture["expected"]["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id && item["name"] == name)
        .and_then(|item| item["sha256"].as_str())
        .expect("fixture media hash")
}

fn verify_case(root: &Path, work: &Path, fixture: &Value, case: &str) -> Result<()> {
    let info = &fixture["cases"][case];
    let protected = info["protected"].as_bool().unwrap();
    let password = info["password"].as_str();
    let source_profile = PathBuf::from(info["profile"].as_str().unwrap());
    let source_root = PathBuf::from(info["library"].as_str().unwrap());
    let ids = &fixture["ids"];
    let meeting = ids["meeting"].as_str().unwrap();
    let dictation = ids["dictation"].as_str().unwrap();
    let note = ids["note"].as_str().unwrap();
    let deleted = ids["deleted"].as_str().unwrap();
    let deleted_object = ids["deletedObject"].as_str().unwrap();
    let md_attachment = ids["mdAttachment"].as_str().unwrap();
    let image_attachment = ids["imageAttachment"].as_str().unwrap();
    let live_ids: BTreeSet<String> = fixture["liveIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    let deleted_ids = [deleted, deleted_object];
    let secrets: Vec<String> = fixture["secrets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|secret| secret.as_str().unwrap().to_owned())
        .collect();
    let history_key = info["history"].as_str().unwrap();

    for id in [meeting, dictation, note, deleted, deleted_object] {
        Uuid::parse_str(id).map_err(|_| Error::Inconsistent)?;
    }
    let source_marker = info["marker"].as_str().unwrap();
    assert_eq!(read_marker(&source_root)?, source_marker);
    Uuid::parse_str(source_marker).map_err(|_| Error::Inconsistent)?;

    let source = ImportSource::from_folder(&source_profile)?;
    assert_eq!(source.root(), source_root.canonicalize()?);
    assert_eq!(source.protected(), protected);
    let source_snapshot = snapshot(&source_root)?;
    let source_profile_snapshot = snapshot(&source_profile)?;
    let source_pointer = fs::read(source_profile.join("library-location.json"))?;
    assert!(source_profile.join("agent.json").is_file());

    // Exercise the trusted upgrade separately from the sanitized folder
    // import below. This is the real 0.2.5 layout with synthetic credentials.
    let upgrade = source.clone().for_upgrade(&source_profile)?;
    let target = work.join("upgrade").join(case);
    let vault = target.join("vault");
    let mut previous = Library::open_writable(&vault)?;
    previous.remember_location(&target)?;
    drop(previous);
    let previous = Library::open_exclusive(&vault, || Library::open_writable(&vault))?;
    if protected {
        previous.import_with_device_key(&target, &upgrade, None, &TestKeychain, |_| {
            Ok(Box::new(TestKeychain))
        })?;
    } else {
        previous.import_library_copy(&target, &upgrade, None)?;
    }
    drop(previous);
    let migrated_root = library_location(&target, None)?;
    let migrated = open_read(&migrated_root, protected)?;
    let original = open_read(&source_root, protected)?;
    assert_eq!(migrated.encrypted(), protected);
    assert!(migrated.get(meeting).is_some());
    assert_ne!(migrated.settings()["cliEnabled"], true);
    for field in ["dictation", "meeting", "repo", "autoSync"] {
        assert_eq!(
            migrated.settings()[field],
            original.settings()[field],
            "{field}"
        );
    }
    for key in [
        "token",
        "passphrase",
        "openai",
        "deepseek",
        "polza",
        "openrouter",
    ] {
        assert!(
            original.settings()["keys"][key]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert!(migrated.settings()["keys"][key] == original.settings()["keys"][key]);
    }
    if protected {
        assert!(!migrated_root.join("settings.json").exists());
        let backup = migrated.library_password()?;
        assert!(Library::open_with_password(&migrated_root, &backup)?.encrypted());
        assert!(
            migrated.connected_archive_password()?.as_str()
                == original.settings()["keys"]["passphrase"]
        );
        assert_no_secrets(&migrated_root, &secrets, "protected local upgrade")?;
    }
    drop(migrated);
    drop(original);

    let profile = work.join("rust").join(case);
    fs::create_dir_all(&profile)?;
    let first = profile.join("vault");
    let mut current = Library::open_writable(&first)?;
    let mut keep = Entry::new("note", "Private to synthetic Test profile");
    keep.status = "ready".into();
    keep.notes = "Never copied into an imported library".into();
    let keep_id = keep.id.clone();
    current.put(keep)?;
    current.update_settings(json!({
        "uiLanguage": "en",
        "repo": "current/secret-archive",
        "autoSync": true,
        "cliEnabled": true,
        "keys": {
            "token": "CURRENT_SYNTHETIC_TOKEN_025",
            "openai": "CURRENT_SYNTHETIC_KEY_025"
        }
    }))?;
    current.remember_location(&profile)?;
    let first_snapshot = snapshot(&first)?;
    let pointer_first = fs::read(profile.join("library-location.json"))?;

    if protected {
        let no_new_copy = || -> Result<()> {
            assert!(fs::read_dir(&profile)?.all(|item| {
                !item
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("Imported")
            }));
            Ok(())
        };
        assert!(matches!(
            current.import_library_copy(&profile, &source, None),
            Err(Error::Locked)
        ));
        assert!(
            current
                .import_library_copy(&profile, &source, Some("неверный пароль 0.2.5"))
                .is_err()
        );
        assert_eq!(library_location(&profile, None)?, first);
        assert_eq!(Library::previous_library(&profile)?, None);
        assert_eq!(
            fs::read(profile.join("library-location.json"))?,
            pointer_first
        );
        assert_eq!(snapshot(&first)?, first_snapshot);
        assert_eq!(snapshot(&source_root)?, source_snapshot);
        assert_eq!(snapshot(&source_profile)?, source_profile_snapshot);
        assert_eq!(
            fs::read(source_profile.join("library-location.json"))?,
            source_pointer
        );
        no_new_copy()?;
    }

    current.import_library_copy(&profile, &source, password)?;
    drop(current);

    assert_eq!(snapshot(&source_root)?, source_snapshot);
    assert_eq!(snapshot(&source_profile)?, source_profile_snapshot);
    assert_eq!(
        fs::read(source_profile.join("library-location.json"))?,
        source_pointer
    );

    let copy_root = library_location(&profile, None)?;
    assert_ne!(copy_root, first);
    assert!(copy_root.starts_with(profile.canonicalize()?));
    assert!(
        copy_root
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("Imported library ")),
        "unexpected imported directory"
    );
    assert_eq!(
        Library::previous_library(&profile)?.as_deref(),
        Some(first.as_path())
    );
    let copy_marker = read_marker(&copy_root)?;
    assert!(Uuid::parse_str(&copy_marker).is_ok());
    assert_ne!(copy_marker, source_marker);
    assert_eq!(read_marker(&source_root)?, source_marker);
    assert!(!profile.join("agent.json").exists());

    let source_lib = open_read(&source_root, protected)?;
    let copy_lib = open_writable(&copy_root, protected)?;
    assert_eq!(copy_lib.encrypted(), protected);
    let actual_ids: BTreeSet<String> = copy_lib
        .entries()
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    assert_eq!(actual_ids, live_ids);
    for id in &live_ids {
        assert_eq!(
            serde_json::to_value(copy_lib.get(id).unwrap())?,
            serde_json::to_value(source_lib.get(id).unwrap())?,
            "imported record differs: {id}"
        );
    }
    for id in deleted_ids {
        assert!(copy_lib.get(id).is_none());
        assert!(source_lib.get(id).is_none());
    }

    let expected_records = &fixture["expected"]["records"];
    let meeting_entry = copy_lib.get(meeting).unwrap();
    assert_eq!(
        meeting_entry.title,
        expected_records[meeting]["title"].as_str().unwrap()
    );
    assert_eq!(
        meeting_entry.notes,
        expected_records[meeting]["notes"].as_str().unwrap()
    );
    assert_eq!(
        meeting_entry.recording_notes.as_deref(),
        expected_records[meeting]["recordingNotes"].as_str()
    );
    let track_channels: BTreeSet<&str> = meeting_entry
        .tracks
        .iter()
        .map(|track| track.channel.as_str())
        .collect();
    assert_eq!(track_channels, BTreeSet::from(["mic", "system"]));
    let segment_channels: BTreeSet<&str> = meeting_entry
        .segments
        .iter()
        .map(|segment| segment.channel.as_str())
        .collect();
    assert_eq!(segment_channels, BTreeSet::from(["mic", "system"]));
    for (segment, expected) in meeting_entry
        .segments
        .iter()
        .zip(expected_records[meeting]["segments"].as_array().unwrap())
    {
        assert_eq!(segment.text, expected["text"].as_str().unwrap());
        assert_eq!(segment.channel, expected["channel"].as_str().unwrap());
    }
    assert_eq!(meeting_entry, source_lib.get(meeting).unwrap());
    let dictation_entry = copy_lib.get(dictation).unwrap();
    assert_eq!(
        dictation_entry.notes,
        expected_records[dictation]["notes"].as_str().unwrap()
    );
    assert_eq!(
        dictation_entry.extra["originalDictation"],
        expected_records[dictation]["originalDictation"]
    );
    let note_entry = copy_lib.get(note).unwrap();
    assert_eq!(
        note_entry.title,
        expected_records[note]["title"].as_str().unwrap()
    );
    assert_eq!(
        note_entry.notes,
        expected_records[note]["notes"].as_str().unwrap()
    );
    assert_eq!(note_entry, source_lib.get(note).unwrap());

    let tracks = fixture["tracks"].as_array().unwrap();
    for track in tracks {
        let name = track["name"].as_str().unwrap();
        let expected_channel = track["channel"].as_str().unwrap();
        assert!(name.starts_with(expected_channel));
        let original_audio = source_lib.read_audio(meeting, name)?;
        let copied_audio = copy_lib.read_audio(meeting, name)?;
        assert_eq!(copied_audio, original_audio);
        assert_eq!(hash_hex(&copied_audio), media_hash(fixture, meeting, name));
        assert!(copied_audio.starts_with(b"fLaC"));
    }
    for (file_id, preview, name) in [
        (
            md_attachment,
            false,
            format!("attachment-{md_attachment}.bin"),
        ),
        (
            image_attachment,
            false,
            format!("attachment-{image_attachment}.bin"),
        ),
        (
            md_attachment,
            true,
            format!("attachment-{md_attachment}.thumb"),
        ),
        (
            image_attachment,
            true,
            format!("attachment-{image_attachment}.thumb"),
        ),
    ] {
        let original_bytes = source_lib.attachment(meeting, file_id, preview)?.unwrap();
        let copied_bytes = copy_lib.attachment(meeting, file_id, preview)?.unwrap();
        assert_eq!(copied_bytes, original_bytes);
        assert_eq!(hash_hex(&copied_bytes), media_hash(fixture, meeting, &name));
    }
    let original_markdown = source_lib.read_markdown_attachment(meeting, md_attachment)?;
    let copied_markdown = copy_lib.read_markdown_attachment(meeting, md_attachment)?;
    assert_eq!(copied_markdown.text, original_markdown.text);
    assert!(copied_markdown.text.starts_with('\u{feff}'));
    assert!(copied_markdown.text.contains("План проверки"));

    let source_managed = source_lib.managed_files()?;
    let copy_managed = copy_lib.managed_files()?;
    assert_eq!(copy_managed, source_managed);
    for name in &source_managed {
        if matches!(name.as_str(), "settings.json" | "settings.box") || name.starts_with("sync-") {
            continue;
        }
        assert_eq!(
            fs::read(copy_root.join(name))?,
            fs::read(source_root.join(name))?,
            "copied managed file changed: {name}"
        );
    }
    let suffix = if protected { "box" } else { "json" };
    for id in deleted_ids {
        let name = format!("{id}.{suffix}");
        assert!(copy_managed.contains(&name));
        assert_eq!(
            fs::read(copy_root.join(&name))?,
            fs::read(source_root.join(&name))?,
            "deleted record changed: {id}"
        );
        if !protected {
            let tombstone: Value = serde_json::from_slice(&fs::read(copy_root.join(&name))?)?;
            assert_eq!(tombstone["id"], id);
            assert_eq!(tombstone["deleted"], true);
            if id == deleted_object {
                assert_eq!(tombstone["objectRecord"], true);
                assert_eq!(tombstone["syncDeletedObjects"].as_array().unwrap().len(), 1);
            } else {
                assert_eq!(tombstone["syncConflictOf"], note);
            }
        }
    }
    let history_file = format!("{history_key}.{suffix}");
    assert!(copy_managed.contains(&history_file));
    if !protected {
        let history: Value = serde_json::from_slice(&fs::read(copy_root.join(&history_file))?)?;
        assert_eq!(
            history,
            json!({"revisions": fixture["expected"]["revisions"]})
        );
    }
    if !protected {
        for (id, expected) in fixture["expected"]["transcripts"].as_object().unwrap() {
            let relative = Path::new(id).join("transcript.txt");
            assert_eq!(
                hash_hex(&fs::read(copy_root.join(&relative))?),
                expected.as_str().unwrap()
            );
            assert_eq!(
                fs::read(copy_root.join(&relative))?,
                fs::read(source_root.join(&relative))?
            );
        }
    } else {
        for id in &live_ids {
            assert!(!copy_root.join(id).join("transcript.txt").exists());
        }
    }

    let settings = copy_lib.settings();
    assert_eq!(settings["repo"], "");
    assert_eq!(settings["syncEndpoint"], "");
    assert_eq!(settings["autoSync"], false);
    assert_eq!(settings["audio"], false);
    assert_ne!(settings["cliEnabled"], true);
    assert_ne!(settings["assistantEnabled"], true);
    assert_ne!(settings["autoIndex"], true);
    assert_ne!(settings["markdownObjects"], true);
    assert!(settings.get("keys").is_none());
    assert!(settings.get("recipeRuns").is_none());
    assert_eq!(settings["recipes"], json!([fixture["expected"]["recipe"]]));
    assert_eq!(settings["schedules"], fixture["expected"]["schedules"]);
    assert_eq!(
        settings["summaryPrompt"],
        fixture["expected"]["sourceSettings"]["summaryPrompt"]
    );
    assert_eq!(
        settings["analysisPrompt"],
        fixture["expected"]["sourceSettings"]["analysisPrompt"]
    );
    assert_eq!(
        settings["cleanupPrompt"],
        fixture["expected"]["sourceSettings"]["cleanupPrompt"]
    );
    assert_eq!(
        settings["vocabulary"],
        fixture["expected"]["sourceSettings"]["vocabulary"]
    );
    assert_eq!(
        settings["taskStatuses"],
        fixture["expected"]["sourceSettings"]["taskStatuses"]
    );
    let mut no_secret = secrets.clone();
    no_secret.push("CURRENT_SYNTHETIC_TOKEN_025".into());
    no_secret.push("CURRENT_SYNTHETIC_KEY_025".into());
    let settings_json = serde_json::to_string(settings)?;
    for secret in &no_secret {
        assert!(!settings_json.contains(secret));
    }
    assert_no_secrets(&copy_root, &no_secret, "imported copy")?;
    assert!(!profile.join("agent.json").exists());

    reference(
        root,
        &["verify-copy", path_arg(work), case, path_arg(&copy_root)],
    );
    let copy_snapshot = snapshot(&copy_root)?;
    drop(copy_lib);

    let mut reopened = open_writable(&copy_root, protected)?;
    reopened.remember_location(&profile)?;
    assert_eq!(library_location(&profile, None)?, copy_root);
    assert_eq!(
        Library::previous_library(&profile)?.as_deref(),
        Some(first.as_path())
    );
    assert_eq!(snapshot(&copy_root)?, copy_snapshot);
    reopened.activate_previous_library(&profile, &first)?;
    drop(reopened);

    let restored = Library::open_writable(&first)?;
    assert_eq!(library_location(&profile, None)?, first);
    assert_eq!(
        Library::previous_library(&profile)?.as_deref(),
        Some(copy_root.as_path())
    );
    assert!(restored.get(&keep_id).is_some());
    assert!(restored.get(meeting).is_none());
    drop(restored);
    assert_eq!(snapshot(&first)?, first_snapshot);
    assert_eq!(snapshot(&source_root)?, source_snapshot);
    assert_eq!(snapshot(&source_profile)?, source_profile_snapshot);
    assert_eq!(snapshot(&copy_root)?, copy_snapshot);
    reference(
        root,
        &["verify-copy", path_arg(work), case, path_arg(&copy_root)],
    );
    reference(root, &["verify-source", path_arg(work), case]);

    let mic_name = tracks[0]["name"].as_str().unwrap();
    {
        let mut changed = open_writable(&copy_root, protected)?;
        changed.update(meeting, json!({"notes": "Только в копии после возврата"}))?;
        changed.write_audio(meeting, mic_name, b"changed copy audio")?;
    }
    assert_ne!(snapshot(&copy_root)?, copy_snapshot);
    assert_eq!(snapshot(&source_root)?, source_snapshot);
    assert_eq!(snapshot(&first)?, first_snapshot);
    assert_eq!(snapshot(&source_profile)?, source_profile_snapshot);
    assert_eq!(
        fs::read(source_profile.join("library-location.json"))?,
        source_pointer
    );
    assert_no_secrets(&copy_root, &no_secret, "changed copy")?;
    reference(root, &["verify-source", path_arg(work), case]);
    Ok(())
}

#[test]
#[ignore = "Runs the pinned 0.2.5 Vault via Node and tsx; use cargo test --locked --offline --manifest-path rust/Cargo.toml -p resona-library --test import_025 -- --ignored --nocapture"]
fn public_025_real_format_imports_plain_and_protected_profiles() -> Result<()> {
    let root = repo_root();
    let temp = tempdir()?;
    let work = temp.path().canonicalize()?;
    reference(&root, &["create", path_arg(&work)]);
    let fixture: Value = serde_json::from_slice(&fs::read(work.join("fixture.json"))?)?;
    assert_eq!(
        fixture["reference"],
        "acf59cc0d9807c772b09e6432e91be26bdb5a30873088f930abe3518e861deeb"
    );
    for case in ["plain", "protected"] {
        verify_case(&root, &work, &fixture, case)?;
        eprintln!("0.2.5 {case} import, return and source hashes verified");
    }
    Ok(())
}
