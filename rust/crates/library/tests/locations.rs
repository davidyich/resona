mod support;
use resona_library::{
    Entry, Error, ImportSource, Library, Result, library_destination, library_location, read_marker,
};
#[cfg(feature = "test-channel")]
use resona_library::{OriginalArchive, select_preview, selected_preview};
#[cfg(feature = "test-channel")]
use serde_json::Value;
use serde_json::json;
use std::fs;
use support::TestKeychain;
use tempfile::tempdir;
use uuid::Uuid;

#[test]
fn electron_library_copy_reopens_and_keeps_both_original_folders() -> Result<()> {
    // Resona 0.2.5 stores UUID-named documents beside settings, track and
    // attachment files below the recording UUID, and an optional profile pointer.
    let meeting = "00000000-0000-4000-8000-000000000001";
    let dictation = "00000000-0000-4000-8000-000000000002";
    let attachment = "00000000-0000-4000-8000-000000000003";
    for protected in [false, true] {
        let temp = tempdir()?;
        let source_profile = temp.path().join("Electron");
        let source_root = temp.path().join("Documents/Resona");
        let profile = temp.path().join("GPUI");
        for dir in [
            &source_profile,
            &profile,
            &source_root.join(meeting),
            &source_root.join(dictation),
        ] {
            fs::create_dir_all(dir)?;
        }
        let source_id = Uuid::new_v4().to_string();
        fs::write(source_root.join(".resona-library"), &source_id)?;
        // A marked library may itself contain an unrelated folder named vault.
        fs::create_dir(source_root.join("vault"))?;
        fs::write(source_root.join("vault/settings.json"), b"{}")?;
        let pointer = serde_json::to_vec(&json!({"path":source_root,"id":source_id}))?;
        fs::write(source_profile.join("library-location.json"), &pointer)?;
        fs::write(
            source_root.join("settings.json"),
            serde_json::to_vec(&json!({
                "repo":"old/archive","autoSync":true,"keys":{"token":"old-token"},
                "vocabulary":[{"term":"Resona","aliases":["Резона","ризона"]}],"uiLanguage":"ru",
                "summaryPrompt":"Сначала решение", "excludedAnalysisTypes":["custom:клиент"],
                "recipes":[{"id":attachment,"title":"Разбор","prompt":"Укажи результат",
                    "types":["meeting","custom:клиент"],"range":"relative","days":7,
                    "from":"","to":"","repeat":"weekly","time":"17:05","weekday":3,"since":19,
                    "token":"ignore"}],
                "recipeRuns":{(attachment):"2026-01-02"},
                "schedules":{"weekly":{"enabled":true,"since":42,"weekday":4,"time":"11:45",
                    "model":"saved","provider":"openai","prompt":"Итоги недели","effort":"low",
                    "apiKey":"ignore"}},
                "assistantEnabled":true, "autoIndex":true, "cliEnabled":true
            }))?,
        )?;
        fs::write(
            source_root.join(format!("{meeting}.json")),
            serde_json::to_vec(&json!({
                "id":meeting,"title":"Синтетическая встреча","kind":"meeting","status":"ready",
                "notes":"Заметка","description":"Описание","createdAt":1,"updatedAt":2,"duration":1,
                "tracks":[{"name":"mic-000000.flac","channel":"mic","start":0,"samples":16000},
                    {"name":"system-000000.flac","channel":"system","start":0,"samples":16000}],
                "segments":[{"channel":"system","start":0,"end":1,"text":"Расшифровка","speaker":"Speaker 1"}],
                "objects":[{"type":"file","id":"file-topic","title":"Note","at":0,"file":{"id":attachment,"size":7,"name":"note.md","mime":"text/markdown"}}]
            }))?,
        )?;
        fs::write(
            source_root.join(format!("{dictation}.json")),
            serde_json::to_vec(&json!({
                "id":dictation,"title":"Первый текст","kind":"dictation","status":"ready",
                "notes":"Исправленный текст","originalDictation":"Первичный текст",
                "createdAt":3,"updatedAt":4,"duration":1,"tracks":[],"segments":[],"objects":[]
            }))?,
        )?;
        fs::write(
            source_root.join(meeting).join("mic-000000.flac"),
            b"mic fixture",
        )?;
        fs::write(
            source_root.join(meeting).join("system-000000.flac"),
            b"system fixture",
        )?;
        fs::write(
            source_root
                .join(meeting)
                .join(format!("attachment-{attachment}.bin")),
            b"# Note\n",
        )?;
        fs::write(
            source_root
                .join(meeting)
                .join(format!("attachment-{attachment}.thumb")),
            b"preview fixture",
        )?;
        let sync_state = format!("sync-{}.json", "0".repeat(64));
        fs::write(source_root.join(&sync_state), b"{}")?;
        let history = format!("sync-{}", "1".repeat(64));
        fs::write(
            source_root.join(format!("{history}.json")),
            serde_json::to_vec(&json!({
                "revisions": {(meeting): "a".repeat(64), (dictation): "not-a-revision", "token": "b".repeat(64)},
                "settings": {"accent": "c".repeat(64)}, "token": "old-token"
            }))?,
        )?;
        fs::write(source_root.join("personal.txt"), b"unmanaged")?;
        let password = if protected {
            let mut writer = Library::open_writable(&source_root)?;
            writer.enable_encryption(&TestKeychain, None)?;
            Some(writer.library_password()?)
        } else {
            None
        };
        let original = if let Some(password) = &password {
            Library::open_with_password(&source_root, password)?
        } else {
            Library::open(&source_root)?
        };
        let before = original
            .managed_files()?
            .into_iter()
            .map(|name| Ok((fs::read(source_root.join(&name))?, name)))
            .collect::<Result<Vec<_>>>()?;
        let first = profile.join("vault");
        let mut current = Library::open_writable(&first)?;
        current.remember_location(&profile)?;
        current.update_settings(json!({
            "uiLanguage":"en","repo":"new/archive","autoSync":true,"autoIndex":true,
            "schedules":{"daily":{"enabled":true}},
            "keys":{"token":"new-token","openai":"synthetic-provider-key"}
        }))?;
        current.enable_encryption(&TestKeychain, None)?;
        let current_password = current.library_password()?;
        let keep = Entry::new("note", "Already in GPUI");
        let keep_id = keep.id.clone();
        current.put(keep)?;
        let source = ImportSource::from_folder(&source_profile)?;
        assert_eq!(source.root(), source_root.canonicalize()?);
        assert_eq!(
            ImportSource::from_folder(&source_root)?.root(),
            source.root()
        );
        assert_eq!(source.protected(), protected);
        assert!(
            current
                .import_library_copy(&profile, &ImportSource::from_folder(&first)?, None)
                .is_err()
        );
        if protected {
            assert!(matches!(
                current.import_library_copy(&profile, &source, None),
                Err(Error::Locked)
            ));
            assert!(
                current
                    .import_library_copy(&profile, &source, Some("incorrect"))
                    .is_err()
            );
        }
        assert_eq!(library_location(&profile, None)?, first);
        assert!(Library::previous_library(&profile)?.is_none());
        #[cfg(windows)]
        if !protected {
            use std::os::windows::fs::OpenOptionsExt;
            let pointer = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(profile.join("library-location.json"))?;
            assert!(
                current
                    .import_library_copy(&profile, &source, None)
                    .is_err()
            );
            assert_eq!(library_location(&profile, None)?, first);
            assert_eq!(fs::read_dir(&profile)?.count(), 2);
            drop(pointer);
        }
        current.import_library_copy(&profile, &source, password.as_ref().map(|p| p.as_str()))?;
        let copied_root = library_location(&profile, None)?;
        assert!(copied_root.starts_with(&profile));
        assert_ne!(copied_root, first);
        assert_ne!(read_marker(&copied_root)?, source_id);
        let mut reopened = if let Some(password) = &password {
            Library::open_writable_with_password(&copied_root, password)?
        } else {
            Library::open_writable(&copied_root)?
        };
        assert_eq!(reopened.encrypted(), protected);
        reopened.verify_electron_continuity(&profile, &original)?;
        assert_eq!(
            reopened.read_audio(meeting, "mic-000000.flac")?,
            b"mic fixture"
        );
        assert_eq!(
            reopened.read_audio(meeting, "system-000000.flac")?,
            b"system fixture"
        );
        assert_eq!(
            reopened.attachment(meeting, attachment, false)?.as_deref(),
            Some(b"# Note\n".as_slice())
        );
        assert_eq!(
            reopened.attachment(meeting, attachment, true)?.as_deref(),
            Some(b"preview fixture".as_slice())
        );
        assert_eq!(
            reopened.get(meeting).unwrap().segments[0].extra["speaker"],
            "Speaker 1"
        );
        assert_eq!(
            reopened.get(dictation).unwrap().extra["originalDictation"],
            "Первичный текст"
        );
        assert_eq!(
            reopened.settings()["vocabulary"],
            json!([{"term":"Resona","aliases":["Резона","ризона"]}])
        );
        assert_eq!(reopened.settings()["uiLanguage"], "ru");
        assert_eq!(reopened.settings()["repo"], "");
        assert!(reopened.settings().get("keys").is_none());
        let settings = reopened.settings();
        assert_eq!(
            settings["recipes"],
            json!([{
                "id":attachment,"title":"Разбор","prompt":"Укажи результат",
                "types":["meeting","custom:клиент"],"range":"relative","days":7,
                "from":"","to":"","repeat":"manual","time":"17:05","weekday":3,"since":0
            }])
        );
        assert_eq!(settings["summaryPrompt"], "Сначала решение");
        assert_eq!(settings["excludedAnalysisTypes"], json!(["custom:клиент"]));
        assert_eq!(
            settings["schedules"],
            json!({"weekly":{
                "enabled":false,"since":0,"weekday":4,"time":"11:45","model":"saved",
                "provider":"openai","prompt":"Итоги недели","effort":"low"
            }})
        );
        assert!(settings.get("recipeRuns").is_none());
        assert_ne!(settings["assistantEnabled"], true);
        assert_ne!(settings["cliEnabled"], true);
        assert_ne!(reopened.settings()["autoIndex"], true);
        assert_eq!(reopened.settings()["autoSync"], false);
        let suffix = if protected { "box" } else { "json" };
        assert_eq!(
            reopened
                .managed_files()?
                .into_iter()
                .filter(|name| name.starts_with("sync-"))
                .collect::<Vec<_>>(),
            [format!("{history}.{suffix}")]
        );
        if !protected {
            let saved = fs::read(copied_root.join(format!("{history}.json")))?;
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&saved)?,
                json!({"revisions": {(meeting): "a".repeat(64)}})
            );
        }
        assert!(!copied_root.join("personal.txt").exists());
        reopened.update(dictation, json!({"notes":"Only in GPUI copy"}))?;
        // Normal startup remembers the active location again.
        reopened.remember_location(&profile)?;
        assert_eq!(
            Library::previous_library(&profile)?.as_deref(),
            Some(first.as_path())
        );
        // The old Electron library already occupies Documents/Resona. The
        // profile copy, not Electron, contains the more recent edit.
        drop(reopened);
        let mut reopened = Library::open_exclusive(&copied_root, || match &password {
            Some(password) => Library::open_writable_with_password(&copied_root, password),
            None => Library::open_writable(&copied_root),
        })?;
        reopened.upgrade_profile_import(&profile, || Some(temp.path().join("Documents")))?;
        assert_eq!(reopened.root(), temp.path().join("Documents/Resona (2)"));
        assert_eq!(reopened.get(dictation).unwrap().notes, "Only in GPUI copy");
        assert!(copied_root.join(".resona-library").is_file());
        let copied_root = reopened.root().to_owned();
        reopened.activate_previous_library(&profile, &first)?;
        assert_eq!(library_location(&profile, None)?, first);
        assert_eq!(
            Library::open_with_password(&first, &current_password)?
                .get(&keep_id)
                .unwrap()
                .title,
            "Already in GPUI"
        );
        assert_eq!(
            Library::previous_library(&profile)?.as_deref(),
            Some(copied_root.as_path())
        );
        for (bytes, name) in before {
            assert_eq!(fs::read(source_root.join(name))?, bytes);
        }
        assert_eq!(read_marker(&source_root)?, source_id);
        assert_eq!(
            fs::read(source_profile.join("library-location.json"))?,
            pointer
        );
        assert_eq!(fs::read(source_root.join("personal.txt"))?, b"unmanaged");
    }
    Ok(())
}

#[test]
fn previous_location_can_recover_from_a_failed_launch() -> Result<()> {
    let temp = tempdir()?;
    let profile = temp.path().join("GPUI");
    let previous = profile.join("vault");
    let source = temp.path().join("Electron");
    let mut old = Library::open_writable(&source)?;
    old.put(Entry::new("note", "Imported"))?;
    drop(old);
    fs::write(source.join("settings.json"), b"{}")?;
    let mut original = Library::open_writable(&previous)?;
    let entry = Entry::new("note", "Previous content");
    let metadata = previous.join(format!("{}.json", entry.id));
    original.put(entry)?;
    original.remember_location(&profile)?;
    original.import_library_copy(&profile, &ImportSource::from_folder(&source)?, None)?;
    let imported = library_location(&profile, None)?;
    let active = Library::open_writable(&imported)?;
    let saved = fs::read(&metadata)?;
    fs::write(&metadata, b"broken metadata")?;
    assert!(
        active
            .activate_previous_library(&profile, &previous)
            .is_err()
    );
    assert_eq!(library_location(&profile, None)?, imported);
    fs::write(&metadata, saved)?;
    let lease = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    assert!(matches!(
        active.activate_previous_library(&profile, &previous),
        Err(Error::InUse)
    ));
    drop(lease);
    drop(active);
    fs::remove_file(imported.join(".resona-library"))?;
    assert!(library_location(&profile, None).is_err());
    Library::restore_previous_library(&profile, &previous)?;
    assert_eq!(library_location(&profile, None)?, previous);
    assert_eq!(
        Library::previous_library(&profile)?.as_deref(),
        Some(imported.as_path())
    );
    Ok(())
}

#[test]
#[cfg(feature = "test-channel")]
fn test_cache_rejects_replaced_sources_and_expires_on_external_recovery_change() -> Result<()> {
    use resona_library::Keychain;
    struct TestSafe;
    impl Keychain for TestSafe {
        fn encrypt_string(&self, value: &str) -> Result<Vec<u8>> {
            let mut out = b"test:".to_vec();
            out.extend(TestKeychain.encrypt_string(value)?);
            Ok(out)
        }
        fn decrypt_string(&self, bytes: &[u8]) -> Result<String> {
            TestKeychain.decrypt_string(bytes.strip_prefix(b"test:").ok_or(Error::Locked)?)
        }
    }
    let temp = tempdir()?;
    let stable = temp.path().join("stable");
    let test = temp.path().join("test");
    fs::create_dir(&stable)?;
    fs::create_dir(&test)?;
    let root = stable.join("vault");
    let mut source = Library::open_writable(&root)?;
    source.remember_location(&stable)?;
    source.update_settings(json!({"uiLanguage":"en","listen":false}))?;
    source.enable_encryption(&TestKeychain, None)?;
    let password = source.library_password()?;
    let original = fs::read(root.join("master.key"))?;
    drop(source);
    let no_store = Library::open_test(&root, &test, None, Some(&password), true)?;
    assert!(no_store.recovered() && no_store.is_preview());
    assert!(!test.join("unlocks").exists());
    drop(no_store);
    let open = |pass: Option<&str>| {
        Library::open_test(&root, &test, Some(Box::new(TestSafe)), pass, false)
    };
    let mut writer = open(Some(&password))?;
    assert!(!writer.recovered());
    writer.use_archive_password("Test archive")?;
    drop(writer);
    let full = open(None)?;
    assert_eq!(full.library_password()?.as_str(), "Test archive");
    drop(full);
    assert_eq!(fs::read(root.join("master.key"))?, original);
    let renamed = stable.join("new location");
    fs::rename(&root, &renamed)?;
    assert!(Library::open_test(&renamed, &test, Some(Box::new(TestSafe)), None, true).is_err());
    fs::rename(renamed, &root)?;
    let marker = root.join(".resona-library");
    let identity = fs::read(&marker)?;
    fs::write(&marker, Uuid::new_v4().to_string())?;
    assert!(open(None).is_err());
    fs::write(marker, identity)?;
    drop(open(None)?);
    let mut source = Library::open_with_keychain(&root, &TestKeychain, true)?;
    source.use_archive_password("Changed externally")?;
    drop(source);
    assert!(open(None).is_err());
    drop(open(Some("Changed externally"))?);
    drop(open(None)?);
    Ok(())
}

#[test]
fn erase_stages_only_managed_files_and_rolls_back_a_locked_profile() -> Result<()> {
    for encrypted in [false, true] {
        let temp = tempdir()?;
        let root = temp.path().join("vault");
        let profile = temp.path().join("test");
        fs::create_dir(&profile)?;
        let mut lib = Library::open_writable(&root)?;
        lib.remember_location(&profile)?;
        lib.update_settings(json!({"showObjects":true,"keys":{"test":"synthetic"}}))?;
        let mut entry = Entry::new("meeting", "Temporary");
        entry.status = "ready".into();
        let id = entry.id.clone();
        lib.put(entry)?;
        lib.write_audio(&id, "system-000000.flac", b"fixture")?;
        if encrypted {
            lib.enable_encryption(&TestKeychain, None)?;
        }
        let own = lib
            .managed_files()?
            .into_iter()
            .chain([".resona-library".to_string()])
            .map(|name| Ok((name.clone(), fs::read(root.join(name))?)))
            .collect::<Result<Vec<_>>>()?;
        let private = root.join(id).join("personal.txt");
        fs::write(&private, b"unrelated")?;
        let pointer = profile.join("library-location.json");
        assert!(
            Library::open_with_keychain(&root, &TestKeychain, false)?
                .erase(&profile)
                .is_err()
        );
        assert!(lib.erase(temp.path()).is_err());
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _lock = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&pointer)?;
            assert!(lib.erase(&profile).is_err());
            assert!(lib.is_writable());
            assert!(fs::read_dir(&root)?.flatten().all(|e| {
                !e.file_name()
                    .to_string_lossy()
                    .starts_with(".resona-erase-")
            }));
        }
        for (name, expected) in &own {
            assert_eq!(fs::read(root.join(name))?, *expected);
        }
        assert_eq!(library_location(&profile, None)?, root);
        lib.erase(&profile)?;
        assert!(!lib.is_writable());
        assert!(lib.update_settings(json!({"theme":"dark"})).is_err());
        assert!(!pointer.exists());
        assert!(own.into_iter().all(|(name, _)| !root.join(name).exists()));
        assert_eq!(fs::read(&private)?, b"unrelated");
    }
    Ok(())
}

#[test]
fn relocation_preserves_nonlibrary_files_and_checks_marker_before_open() -> Result<()> {
    for encrypted in [false, true] {
        let temp = tempdir()?;
        let root = temp.path();
        let profile = root.join("profile");
        let documents = root.join("documents");
        let selected = root.join("selected");
        let app = root.join("app");
        for dir in [&profile, &documents, &selected, &app] {
            fs::create_dir(dir)?
        }
        assert_eq!(library_location(&profile, None)?, profile.join("vault"));
        fs::create_dir(documents.join("Resona"))?;
        fs::write(documents.join("Resona/keep"), "foreign")?;
        let from = library_location(&profile, Some(&documents))?;
        assert_eq!(from, documents.join("Resona (2)"));
        let mut lib = Library::open_writable(&from)?;
        lib.remember_location(&profile)?;
        let mut entry = Entry::new("note", "Review");
        entry.status = "ready".into();
        let id = entry.id.clone();
        lib.put(entry)?;
        lib.write_audio(&id, "mic-000003.flac", b"data")?;
        if encrypted {
            lib.enable_encryption(&TestKeychain, None)?
        }
        for folder in [&from, &profile, &app] {
            assert!(library_destination(folder, &from, &profile, &app).is_err())
        }
        fs::write(from.join(&id).join("mine"), "private")?;
        fs::write(selected.join("mine"), "keep")?;
        assert!(lib.relocate(&profile, &selected, &app)?);
        assert_eq!(lib.root(), selected.join("Resona"));
        assert_eq!(fs::read(from.join(&id).join("mine"))?, b"private");
        assert_eq!(fs::read(selected.join("mine"))?, b"keep");
        assert!(!from.join(".resona-library").exists());
        lib.update(&id, json!({"notes":"moved"}))?;
        let dest = library_location(&profile, None)?;
        let reopened = Library::open_with_keychain(&dest, &TestKeychain, false)?;
        assert_eq!(reopened.read_audio(&id, "mic-000003.flac")?, b"data");
        assert_eq!(reopened.get(&id).unwrap().notes, "moved");
        fs::write(dest.join(".resona-library"), Uuid::new_v4().to_string())?;
        assert!(matches!(
            library_location(&profile, None),
            Err(Error::Changed)
        ));
        assert!(lib.update(&id, json!({"notes":"wrong folder"})).is_err());
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-channel")]
fn preview_edits_are_bound_to_source_revision_and_never_own_original_media() -> Result<()> {
    for encrypted in [false, true] {
        let temp = tempdir()?;
        let stable = temp.path().join("stable");
        let test = temp.path().join("test");
        fs::create_dir(&stable)?;
        fs::create_dir(&test)?;
        let root = stable.join("vault");
        let mut source = Library::open_writable(&root)?;
        source.remember_location(&stable)?;
        source.update_settings(json!({
            "repo":"unused","encrypted":false,"cliEnabled":true,"autoSync":true,"theme":"dark",
            "keys":{"token":"synthetic","openai":"original","deepseek":"original","passphrase":"synthetic"},
            "schedules":{"weekly":{"enabled":true,"model":"scheduled"}},"recipes":[{"repeat":"weekly","since":30}]
        }))?;
        source.put(Entry::new("meeting", "Live"))?;
        let mut entry = Entry::new("meeting", "Review");
        entry.status = "ready".into();
        let id = entry.id.clone();
        source.put(entry)?;
        source.write_audio(&id, "mic-000001.flac", b"sample")?;
        source.update(
            &id,
            json!({"tracks":[{"channel":"mic","name":"mic-000001.flac","start":0,"samples":1}]}),
        )?;
        if encrypted {
            source.enable_encryption(&TestKeychain, None)?
        }
        select_preview(&test, &stable, true)?;
        assert_eq!(selected_preview(&test, &stable)?.unwrap(), root);
        let before = source
            .managed_files()?
            .into_iter()
            .map(|name| Ok((name.clone(), fs::read(root.join(name))?)))
            .collect::<Result<Vec<_>>>()?;
        let preview = || Library::preview_with_keychain(&root, &test, &TestKeychain);
        let mut view = preview()?;
        assert!(view.is_preview());
        assert!(source.original_archive().is_none());
        assert_eq!(view.encrypted(), encrypted);
        let archive = OriginalArchive {
            repo: "unused".into(),
            encrypted: false,
            connected: true,
            auto_sync: true,
        };
        assert_eq!(view.original_archive(), Some(&archive));
        let snapshot = view.read_snapshot();
        assert_eq!(snapshot.original_archive(), Some(&archive));
        assert_eq!(view.entries().len(), 1);
        assert_eq!(view.settings()["keys"]["openai"], "original");
        assert_eq!(view.settings()["keys"]["token"], "");
        assert_eq!(view.settings()["schedules"]["weekly"]["enabled"], false);
        assert_eq!(view.settings()["recipes"][0]["repeat"], "manual");
        assert!(view.available(&id));
        assert!(view.write_audio(&id, "mic-000001.flac", b"unsafe").is_err());
        assert_eq!(
            view.audio_source(&id)?.read_audio("mic-000001.flac")?,
            b"sample"
        );
        view.update(&id, json!({"notes":"trial"}))?;
        view.update_settings(json!({"keys":{"deepseek":"test-only","token":"forbidden"},"cliEnabled":true,"autoSync":true}))?;
        assert_eq!(view.original_archive(), Some(&archive));
        assert_eq!(view.settings()["cliEnabled"], false);
        assert_eq!(view.settings()["repo"], "");
        if !encrypted {
            let delta: Value =
                serde_json::from_slice(&fs::read(view.root().join("settings.json"))?)?;
            assert_eq!(delta, json!({"keys":{"deepseek":"test-only"}}));
        }
        let mut again = preview()?;
        assert_eq!(again.get(&id).unwrap().notes, "trial");
        assert!(again.managed_files()?.iter().all(|n| !n.contains("flac")
            && !n.contains("transcript")
            && (!encrypted || n.ends_with(".box"))));
        assert!(again.disable_encryption().is_err());
        again.remove(&id)?;
        assert!(preview()?.entries().is_empty());
        for (name, old) in before {
            assert_eq!(fs::read(root.join(name))?, old)
        }
        source.update(&id, json!({"notes":"changed in primary"}))?;
        source.update_settings(json!({"keys":{"openai":"rotated","token":""},"theme":"light","repo":"new/repo","autoSync":false,"encrypted":true}))?;
        let fresh = preview()?;
        assert_eq!(
            fresh.original_archive(),
            Some(&OriginalArchive {
                repo: "new/repo".into(),
                encrypted: true,
                connected: false,
                auto_sync: false
            })
        );
        assert_eq!(snapshot.original_archive(), Some(&archive));
        assert_eq!(view.original_archive(), Some(&archive));
        assert_eq!(fresh.get(&id).unwrap().notes, "changed in primary");
        assert_eq!(fresh.settings()["keys"]["openai"], "rotated");
        assert_eq!(fresh.settings()["keys"]["deepseek"], "test-only");
        assert_eq!(fresh.settings()["theme"], "light");
        select_preview(&test, &stable, false)?;
        assert!(selected_preview(&test, &stable)?.is_none());
    }
    Ok(())
}

#[test]
#[cfg(feature = "test-channel")]
#[ignore = "Checks Test overlay metadata against the B3 Vault using Node and tsx"]
fn b3_original_archive_is_display_only_and_never_saved() -> Result<()> {
    use std::{path::Path, process::Command};

    fn compare(root: &Path, view: &Library) -> Result<()> {
        let output = Command::new("node")
            .args(["--import", "tsx", "tests/interop.mjs", "preview-archive"])
            .arg(root)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected: Value = serde_json::from_slice(&output.stdout)?;
        let archive = view.original_archive().unwrap();
        assert_eq!(
            expected,
            json!({
                "archive":{"repo":archive.repo,"encrypted":archive.encrypted,
                    "connected":archive.connected,"autoSync":archive.auto_sync},
                "protected":view.encrypted(),
                "provider":view.settings()["syncProvider"]
            })
        );
        assert_eq!(view.settings()["repo"], "");
        assert_eq!(view.settings()["keys"]["token"], "");
        assert_eq!(view.settings()["keys"]["passphrase"], "");
        assert_eq!(view.settings()["autoSync"], false);
        assert!(matches!(
            resona_library::sync::SyncSnapshot::capture(view),
            Err(Error::ReadOnly)
        ));
        Ok(())
    }

    fn check_files(dir: &Path) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                check_files(&entry.path())?;
            } else {
                let bytes = fs::read(entry.path())?;
                for value in [
                    "originalArchive",
                    "original-archive-A",
                    "original-archive-B",
                    "TEST-SECRET",
                    "FORBIDDEN-OVERRIDE",
                ] {
                    assert!(!bytes.windows(value.len()).any(|s| s == value.as_bytes()));
                }
            }
        }
        Ok(())
    }

    for protected in [false, true] {
        let temp = tempdir()?;
        let root = temp.path();
        let test = root.join("test");
        let vault = root.join("vault");
        fs::create_dir(&test)?;
        let mut source = Library::open_writable(&vault)?;
        source.remember_location(root)?;
        source.update_settings(json!({"syncProvider":"github","theme":"dark","listen":false}))?;
        if protected {
            source.enable_encryption(&TestKeychain, None)?;
        }
        let open = || Library::open_test(&vault, &test, Some(Box::new(TestKeychain)), None, true);
        let mut view = open()?;
        let blank = OriginalArchive {
            repo: String::new(),
            connected: false,
            encrypted: true,
            auto_sync: false,
        };
        assert_eq!(view.original_archive(), Some(&blank));
        compare(root, &view)?;
        view.update_settings(json!({
            "repo":"FORBIDDEN-OVERRIDE","encrypted":false,"autoSync":true,
            "keys":{"token":"FORBIDDEN-OVERRIDE","passphrase":"FORBIDDEN-OVERRIDE"},
            "theme":"light"
        }))?;
        assert_eq!(view.original_archive(), Some(&blank));
        source.update_settings(json!({"repo":"original-archive-A","autoSync":true,
            "encrypted":true, "keys":{"token":"TEST-SECRET","passphrase":"TEST-SECRET"}}))?;
        let connected = open()?;
        assert_eq!(connected.settings()["encrypted"], false);
        assert_eq!(connected.settings()["theme"], "light");
        assert!(connected.original_archive().unwrap().connected);
        assert!(connected.original_archive().unwrap().encrypted);
        compare(root, &connected)?;
        source.update_settings(
            json!({"syncProvider":"cloudflare","repo":"original-archive-B",
            "encrypted":false,"autoSync":false,"keys":{"token":""}}),
        )?;
        let disconnected = open()?;
        assert!(!disconnected.original_archive().unwrap().connected);
        compare(root, &disconnected)?;
        source.update_settings(json!({"repo":"","keys":{"token":"TEST-SECRET"}}))?;
        compare(root, &open()?)?;
        check_files(&test)?;
        assert!(source.original_archive().is_none());
        drop(source);
        let full = Library::open_test(&vault, &test, Some(Box::new(TestKeychain)), None, false)?;
        assert!(full.original_archive().is_none());
        assert_eq!(full.settings()["keys"]["token"], "TEST-SECRET");
    }
    Ok(())
}

#[test]
fn upgrade_requires_the_previous_records_and_keeps_new_native_edits() -> Result<()> {
    let dir = tempdir()?;
    let old = dir.path().join("old");
    let native = dir.path().join("native");
    fs::create_dir_all(&native)?;
    let mut source = Library::open_writable(&old)?;
    let note = Entry::new("note", "before");
    let id = note.id.clone();
    source.put(note)?;
    source.update_settings(json!({"onboarded":true}))?;
    let mut blank = Library::open_writable(native.join("vault"))?;
    blank.remember_location(&native)?;
    assert!(blank.verify_electron_continuity(&native, &source).is_err());
    blank.import_library_copy(&native, &ImportSource::from_folder(&old)?, None)?;
    let mut current = Library::open_writable(library_location(&native, None)?)?;
    current.update(&id, json!({"title":"after"}))?;
    current.verify_electron_continuity(&native, &source)?;
    source.put(Entry::new("note", "only in Electron"))?;
    assert!(
        current
            .verify_electron_continuity(&native, &source)
            .is_err()
    );
    drop(current);
    let reopened = Library::open(library_location(&native, None)?)?;
    assert_eq!(reopened.get(&id).unwrap().title, "after");
    Ok(())
}
