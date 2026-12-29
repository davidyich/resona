use super::*;
use crate::{Entry, Keychain, library_location};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{ErrorKind, Read},
    process::Command,
};

const TRACK: &str = "mic-000001.flac";
const AUDIO: &[u8] = &[42; 192 * 1024];
const CHILD_PROFILE: &str = "RESONA_IMPORT_INTERRUPT_FIXTURE";

struct TestKeychain;

impl Keychain for TestKeychain {
    fn encrypt_string(&self, value: &str) -> Result<Vec<u8>> {
        Ok(value.bytes().rev().collect())
    }

    fn decrypt_string(&self, value: &[u8]) -> Result<String> {
        String::from_utf8(value.iter().rev().copied().collect()).map_err(|_| Error::Locked)
    }
}

fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, [u8; 32]>> {
    fn collect(dir: &Path, root: &Path, hashes: &mut BTreeMap<PathBuf, [u8; 32]>) -> Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_dir() {
                collect(&path, root, hashes)?;
            } else {
                hashes.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    Sha256::digest(fs::read(&path)?).into(),
                );
            }
        }
        Ok(())
    }
    let mut hashes = BTreeMap::new();
    collect(root, root, &mut hashes)?;
    Ok(hashes)
}

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    profile: PathBuf,
    previous: PathBuf,
    recording: String,
    deleted: String,
    password: Option<zeroize::Zeroizing<String>>,
}

impl Fixture {
    fn new(protected: bool) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("Electron");
        let profile = temp.path().join("GPUI");
        let previous = profile.join("vault");
        let mut current = Library::open_writable(&previous)?;
        let mut old = Entry::new("note", "Previous library");
        old.status = "ready".into();
        current.put(old)?;
        current.remember_location(&profile)?;
        let root = source.join("vault");
        let mut original = Library::open_writable(&root)?;
        original.remember_location(&source)?;
        original.update_settings(json!({
            "keys":{"token":"synthetic-source-token","openai":"synthetic-source-key"},
            "cliEnabled":true
        }))?;
        let mut recording = Entry::new("meeting", "Imported recording");
        recording.status = "ready".into();
        recording.notes = "From the source library".into();
        let id = recording.id.clone();
        original.put(recording)?;
        original.write_audio(&id, TRACK, AUDIO)?;
        original.write_audio(&id, "system-000001.flac", b"second track")?;
        let deleted = Entry::new("note", "Removed from the source library");
        let deleted_id = deleted.id.clone();
        original.put(deleted)?;
        original.remove(&deleted_id)?;
        let password = if protected {
            original.enable_encryption(&TestKeychain, None)?;
            Some(original.library_password()?)
        } else {
            None
        };
        Ok(Self {
            _temp: temp,
            source,
            profile,
            previous,
            recording: id,
            deleted: deleted_id,
            password,
        })
    }

    fn password(&self) -> Option<&str> {
        self.password.as_ref().map(|value| value.as_str())
    }

    fn prior_writer(&self) -> Result<Library> {
        Library::open_exclusive(&self.previous, || Library::open_writable(&self.previous))
    }

    fn copy_writer(&self, root: &Path) -> Result<Library> {
        Library::open_exclusive(root, || match self.password() {
            Some(password) => Library::open_writable_with_password(root, password),
            None => Library::open_writable(root),
        })
    }

    fn retry_and_return(&self, source: &ImportSource) -> Result<PathBuf> {
        let prior = self.prior_writer()?;
        prior.import_library_copy(&self.profile, source, self.password())?;
        drop(prior);
        let root = library_location(&self.profile, None)?;
        assert_ne!(root, self.previous);
        let mut copy = self.copy_writer(&root)?;
        assert_eq!(
            copy.get(&self.recording).unwrap().notes,
            "From the source library"
        );
        assert_eq!(copy.read_audio(&self.recording, TRACK)?, AUDIO);
        assert_eq!(
            copy.read_audio(&self.recording, "system-000001.flac")?,
            b"second track"
        );
        assert_eq!(copy.deleted[&self.deleted]["deleted"], true);
        assert!(copy.settings().get("keys").is_none());
        assert_ne!(copy.settings()["cliEnabled"], true);
        copy.update(&self.recording, json!({"notes":"Only in the copy"}))?;
        drop(copy);
        let reopened = self.copy_writer(&root)?;
        assert_eq!(
            reopened.get(&self.recording).unwrap().notes,
            "Only in the copy"
        );
        reopened.activate_previous_library(&self.profile, &self.previous)?;
        assert_eq!(library_location(&self.profile, None)?, self.previous);
        assert_eq!(
            Library::previous_library(&self.profile)?,
            Some(root.clone())
        );
        Ok(root)
    }
}

fn write_partial_track(input: &mut fs::File, output: &mut fs::File) -> Result<()> {
    assert_eq!(std::io::copy(&mut input.take(65536), output)?, 65536);
    output.sync_all()?;
    Ok(())
}

#[test]
fn copy_uses_saved_electron_preferences_with_local_fallback() -> Result<()> {
    let fixture = Fixture::new(false)?;
    let mut prior = fixture.prior_writer()?;
    let order = json!([
        "all",
        "vocabulary",
        "calendar",
        "tasks",
        "objects",
        "dictation"
    ]);
    prior.update_settings(json!({
        "uiLanguage": "en", "theme": "light", "accent": "purple", "sectionOrder": order,
        "dictationInsertion": "animated", "dictation": "parakeet", "dictationChosen": false,
        "meeting": "whisper", "autoTranscribe": true, "listen": false,
        "micId": "local-mic", "hotkey": "F8", "notificationSeconds": "10",
        "meetingKeys": {"start": "F7", "unknown": "synthetic-secret-local"},
        "provider": "deepseek", "models": {"deepseek": "local-analysis"},
        "assistantProvider": "polza", "assistantModels": {"polza": "local-chat"},
        "effort": {"deepseek": "low"}, "keys": {"openai": "synthetic-secret-local"},
        "repo": "local/archive", "autoSync": true,
        "schedules": {"daily": {"enabled": true, "model": "local-summary", "effort": "low"}}
    }))?;
    // Store Electron's JSON directly so Rust's preference normalization cannot
    // replace missing or malformed settings before the import reads them.
    let source_root = fixture.source.join("vault");
    let mut source_settings = json!({
            "uiLanguage": "ru", "theme": "dark", "accent": 42, "sectionOrder": ["tasks"],
            "showObjects": true, "showTasks": false, "language": "auto",
            "dictationInsertion": "bad", "dictation": "gigaam", "tinyasrLanguages": "ru,en", "meeting": "openai",
            "cloudModel": "gpt-transcribe", "autoTranscribe": true, "quietMinutes": 10,
            "listen": true, "micId": "source-mic", "hotkey": "F9", "notificationSeconds": "20",
            "provider": "unknown", "models": {"openai": "source-analysis", "deepseek": true},
            "assistantProvider": "openrouter", "assistantModel": "source-chat",
            "assistantEffort": {"openrouter": "high", "unexpected": "synthetic-secret-source"},
            "effort": {"deepseek": "unknown"}, "objectMode": "automatic",
            "excludedAnalysisTypes": ["project", "custom:client"]
    });
    let automation = json!({
            "cleanupProvider": "polza", "cleanupModel": "source-cleanup", "cleanupPrompt": "Keep the text",
            "autoIndex": true, "assistantEnabled": true, "dictationCleanup": true,
            "keys": {"token": "synthetic-secret-source"}, "cliEnabled": true,
            "repo": "source/archive", "syncEndpoint": "https://example.invalid", "autoSync": true,
            "audio": true, "startup": true, "integration": {"token": "synthetic-secret-source"},
            "recipes": [{"id": "recipe", "repeat": "weekly", "since": 42, "title": "Weekly",
                "types": ["note"], "apiKey": "synthetic-secret-source"}],
            "recipeRuns": {"recipe": "2026-12-01"},
            "schedules": {"daily": {"enabled": true, "since": 42, "time": "07:30",
                "provider": "openai", "model": {"token": "synthetic-secret-source"}}}
    });
    source_settings
        .as_object_mut()
        .unwrap()
        .extend(automation.as_object().unwrap().clone());
    fs::write(
        source_root.join("settings.json"),
        serde_json::to_vec(&source_settings)?,
    )?;
    let previous_before = snapshot(&fixture.previous)?;
    let source_before = snapshot(&fixture.source)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    prior.import_library_copy(&fixture.profile, &source, None)?;

    let copy = Library::open(library_location(&fixture.profile, None)?)?;
    let prefs = copy.settings();
    assert_eq!(prefs["uiLanguage"], "ru");
    assert_eq!(prefs["theme"], "dark");
    assert_eq!(prefs["accent"], "purple");
    assert_eq!(
        prefs["sectionOrder"],
        json!([
            "tasks",
            "all",
            "dictation",
            "calendar",
            "objects",
            "vocabulary"
        ])
    );
    assert_eq!(prefs["showObjects"], true);
    assert_eq!(prefs["showTasks"], false);
    assert_eq!(prefs["dictationInsertion"], "animated");
    assert_eq!(prefs["tinyasrLanguages"], "ru,en");
    assert_eq!(prefs["dictation"], "gigaam");
    assert_eq!(prefs["dictationChosen"], true);
    assert_eq!(prefs["meeting"], "openai");
    assert_eq!(prefs["cloudModel"], "gpt-transcribe");
    assert_eq!(prefs["autoTranscribe"], false);
    assert_eq!(prefs["quietMinutes"], 10);
    assert_eq!(prefs["micId"], "local-mic");
    assert_eq!(prefs["hotkey"], "F8");
    assert_eq!(prefs["listen"], false);
    assert_eq!(prefs["notificationSeconds"], "10");
    assert_eq!(prefs["meetingKeys"], json!({"start": "F7"}));
    assert_eq!(prefs["provider"], "deepseek");
    assert_eq!(prefs["models"]["deepseek"], "local-analysis");
    assert_eq!(prefs["models"]["openai"], "source-analysis");
    assert_eq!(prefs["effort"]["deepseek"], "low");
    assert_eq!(prefs["assistantProvider"], "openrouter");
    assert_eq!(prefs["assistantModel"], "source-chat");
    assert_eq!(prefs["assistantModels"]["openrouter"], "source-chat");
    assert_eq!(prefs["assistantModels"]["polza"], "local-chat");
    assert_eq!(prefs["assistantEffort"], json!({"openrouter": "high"}));
    assert_eq!(prefs["objectMode"], "automatic");
    assert_eq!(
        prefs["excludedAnalysisTypes"],
        json!(["project", "custom:client"])
    );
    assert_eq!(prefs["cleanupProvider"], "polza");
    assert_eq!(prefs["cleanupModel"], "source-cleanup");
    assert_eq!(prefs["cleanupPrompt"], "Keep the text");
    assert_eq!(prefs["importedArchive"]["repo"], "source/archive");
    assert_eq!(prefs["importedArchive"]["audio"], true);
    assert_eq!(prefs["importedArchive"]["syncEndpoint"], "");
    assert_eq!(prefs["repo"], "");
    assert_eq!(prefs["syncEndpoint"], "");
    assert_eq!(prefs["autoSync"], false);
    assert_eq!(prefs["audio"], false);
    for field in [
        "autoIndex",
        "assistantEnabled",
        "dictationCleanup",
        "cliEnabled",
        "startup",
        "integration",
        "keys",
        "recipeRuns",
    ] {
        assert!(
            prefs.get(field).is_none(),
            "{field} must stay off or absent"
        );
    }
    assert_eq!(
        prefs["recipes"],
        json!([{
            "id": "recipe", "title": "Weekly", "types": ["note"], "repeat": "manual", "since": 0
        }])
    );
    assert_eq!(
        prefs["schedules"]["daily"],
        json!({
        "enabled": false, "since": 0, "time": "07:30", "provider": "openai",
        "model": "local-summary", "effort": "low"
        })
    );
    assert!(!serde_json::to_string(prefs)?.contains("synthetic-secret"));
    assert_eq!(snapshot(&fixture.source)?, source_before);
    assert_eq!(snapshot(&fixture.previous)?, previous_before);
    Ok(())
}

#[test]
fn calendar_import_keeps_event_data_and_ignores_nested_unknown_fields() -> Result<()> {
    let local = json!({"notificationSeconds": 10, "excludedAnalysisTypes": ["task"]});
    let event = json!({
        "id": "calendar-event", "title": "Planning", "start": 1000, "end": 2000, "tags": ["Family"],
        "recurrence": {"frequency": "weekly", "interval": 1, "weekdays": [3],
            "end": {"type": "count", "count": 10}},
        "exceptions": {
            "2026-12-23": {"title": "Moved", "start": 1500, "end": 2000, "tags": []},
            "2026-12-30": null
        }
    });
    let mut source = json!({
        "events": [event], "notificationSeconds": "5", "excludedAnalysisTypes": ["term", "term"],
        "markdownObjects": true, "meeting": "whisperSmall", "autoTranscribe": true
    });
    source["taskSpaces"] = json!([
        {"name":"Personal", "tags":["Family", "Home"], "token":"synthetic-secret"},
        {"name":"Malformed", "tags":[{"secret":"synthetic-secret"}]}
    ]);
    source["events"][0]["recurrence"]["end"]["token"] = "synthetic-secret".into();
    source["events"][0]["exceptions"]["2026-12-23"]["password"] = "synthetic-secret".into();
    source["events"][0]["exceptions"]["synthetic-secret"] = Value::Null;
    let prefs = import_settings(&local, &source, true)?;
    assert_eq!(prefs["events"], json!([event]));
    assert_eq!(
        prefs["taskSpaces"],
        json!([{"name":"Personal","tags":["Family","Home"]}])
    );
    assert_eq!(prefs["markdownObjects"], false);
    assert_eq!(prefs["meeting"], "whisperSmall");
    assert_eq!(prefs["autoTranscribe"], true);
    assert_eq!(prefs["excludedAnalysisTypes"], json!(["task"]));
    assert!(prefs.get("notificationSeconds").is_none());
    Ok(())
}

#[test]
fn completing_an_earlier_copy_keeps_edits_and_never_switches_archives() -> Result<()> {
    for protected in [false, true] {
        let fixture = Fixture::new(protected)?;
        let source = ImportSource::from_folder(&fixture.source)?;
        let mut electron = fixture.copy_writer(source.root())?;
        electron.update_settings(json!({
            "dictation": "gigaam4", "meeting":"parakeet", "repo":"user/old-library",
            "encrypted":true,"audio":true,"autoSync":true,"syncMinutes":10,
            "keys":{"token":"old-device-token","passphrase":"synthetic archive password","openai":"old-provider"}
        }))?;
        drop(electron);
        let before = snapshot(&fixture.source)?;
        let prior = fixture.prior_writer()?;
        prior.import_library_copy(&fixture.profile, &source, fixture.password())?;
        drop(prior);
        let root = library_location(&fixture.profile, None)?;
        let mut copy = fixture.copy_writer(&root)?;
        assert!(copy.settings()["keys"]["token"].is_null());
        copy.update(&fixture.recording, json!({"notes":"New edits in Rust"}))?;
        copy.update_settings(json!({"keys":{"openai":"current-provider"}}))?;
        let other = Fixture::new(protected)?;
        let other_source = ImportSource::from_folder(&other.source)?.for_upgrade(&other.source)?;
        assert!(matches!(
            copy.complete_electron_import(&fixture.profile, &other_source),
            Err(Error::UnrelatedImport)
        ));
        let upgrade = source.for_upgrade(&fixture.source)?;
        copy.complete_electron_import(&fixture.profile, &upgrade)?;
        assert_eq!(copy.settings()["repo"], "user/old-library");
        assert_eq!(copy.settings()["keys"]["token"], "old-device-token");
        assert_eq!(copy.settings()["keys"]["openai"], "current-provider");
        assert_eq!(copy.settings()["autoSync"], true);
        assert_eq!(copy.settings()["dictation"], "gigaam4");
        copy.update_settings(json!({"repo":"user/current","keys":{"token":"current-token"}}))?;
        copy.complete_electron_import(&fixture.profile, &upgrade)?;
        drop(copy);
        assert_eq!(library_location(&fixture.profile, None)?, root);
        let reopened = fixture.copy_writer(&root)?;
        assert_eq!(reopened.settings()["repo"], "user/current");
        assert_eq!(reopened.settings()["keys"]["token"], "current-token");
        assert_eq!(
            reopened.get(&fixture.recording).unwrap().notes,
            "New edits in Rust"
        );
        assert_eq!(snapshot(&fixture.source)?, before);
    }
    Ok(())
}

#[test]
fn local_import_checks_both_stores_before_switching_and_keeps_recovery() -> Result<()> {
    struct Unavailable;
    impl Keychain for Unavailable {
        fn decrypt_string(&self, _: &[u8]) -> Result<String> {
            Err(Error::Locked)
        }
        fn encrypt_string(&self, _: &str) -> Result<Vec<u8>> {
            Err(Error::Locked)
        }
    }
    let fixture = Fixture::new(true)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    let electron = snapshot(&fixture.source)?;
    let prior = fixture.prior_writer()?;
    let before = snapshot(&fixture.profile)?;
    assert!(matches!(
        prior.import_with_device_key(&fixture.profile, &source, None, &Unavailable, |_| panic!(
            "never initialize the destination when the source is locked"
        )),
        Err(Error::Locked)
    ));
    assert!(matches!(
        prior.import_with_device_key(&fixture.profile, &source, None, &TestKeychain, |_| Ok(
            Box::new(Unavailable)
        )),
        Err(Error::Locked)
    ));
    assert_eq!(snapshot(&fixture.profile)?, before);
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    let setup = json!({"onboarded": true});
    prior.import_with_device_key(
        &fixture.profile,
        &source,
        Some(&setup),
        &TestKeychain,
        |_| Ok(Box::new(TestKeychain)),
    )?;
    drop(prior);
    let root = library_location(&fixture.profile, None)?;
    let copy = Library::open_with_keychain(&root, &TestKeychain, false)?;
    assert!(copy.encrypted() && !copy.recovered());
    assert_eq!(copy.settings()["onboarded"], true);
    assert!(copy.settings().get("keys").is_none());
    assert_eq!(copy.read_audio(&fixture.recording, TRACK)?, AUDIO);
    assert_eq!(
        copy.library_password()?.as_str(),
        fixture.password().unwrap()
    );
    assert_eq!(
        fixture
            .copy_writer(&root)?
            .get(&fixture.recording)
            .unwrap()
            .notes,
        "From the source library"
    );
    assert_eq!(snapshot(&fixture.source)?, electron);
    Ok(())
}

#[test]
fn storage_full_during_import_preserves_both_libraries_and_allows_retry() -> Result<()> {
    for protected in [false, true] {
        let fixture = Fixture::new(protected)?;
        let source = ImportSource::from_folder(&fixture.source)?;
        let electron = snapshot(&fixture.source)?;
        let before = snapshot(&fixture.profile)?;
        let prior = fixture.prior_writer()?;
        let result = prior.import_library_copy_using(
            &fixture.profile,
            &source,
            ImportAccess::Manual(fixture.password()),
            prior.settings(),
            |input, output| {
                if input.metadata()?.len() >= AUDIO.len() as u64 {
                    write_partial_track(input, output)?;
                    return Err(std::io::Error::from(ErrorKind::StorageFull).into());
                }
                copy_digest(input, output)
            },
        );
        assert!(matches!(result, Err(Error::Io(e)) if e.kind() == ErrorKind::StorageFull));
        assert_eq!(snapshot(&fixture.source)?, electron);
        assert_eq!(snapshot(&fixture.profile)?, before);
        assert_eq!(fs::read_dir(&fixture.profile)?.count(), 2);
        assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
        drop(prior);
        let original = snapshot(&fixture.previous)?;
        fixture.retry_and_return(&source)?;
        assert_eq!(snapshot(&fixture.source)?, electron);
        assert_eq!(snapshot(&fixture.previous)?, original);
    }
    Ok(())
}

#[test]
fn abandoned_import_child() -> Result<()> {
    let Some(profile) = std::env::var_os(CHILD_PROFILE).map(PathBuf::from) else {
        return Ok(());
    };
    let root = library_location(&profile, None)?;
    let lib = Library::open_exclusive(&root, || Library::open_writable(&root))?;
    let source = ImportSource::from_folder(&profile.parent().unwrap().join("Electron"))?;
    lib.import_library_copy_using(
        &profile,
        &source,
        ImportAccess::Manual(None),
        lib.settings(),
        |input, output| {
            if input.metadata()?.len() == AUDIO.len() as u64 {
                write_partial_track(input, output)?;
                // End the child process while the staging directory and writer are live.
                std::process::exit(86);
            }
            copy_digest(input, output)
        },
    )
}

#[test]
fn abrupt_exit_mid_import_keeps_previous_active_and_retry_uses_another_copy() -> Result<()> {
    let fixture = Fixture::new(false)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    let electron = snapshot(&fixture.source)?;
    let previous = snapshot(&fixture.previous)?;
    let pointer = fixture.profile.join(super::super::POINTER);
    let location = fs::read(&pointer)?;
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "storage::location::import::tests::abandoned_import_child",
            "--nocapture",
        ])
        .env(CHILD_PROFILE, &fixture.profile)
        .status()?;
    assert_eq!(status.code(), Some(86));
    assert_eq!(fs::read(&pointer)?, location);
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    assert_eq!(snapshot(&fixture.source)?, electron);
    assert_eq!(snapshot(&fixture.previous)?, previous);
    let staged = fs::read_dir(&fixture.profile)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.path())
        .find(|path| path != &fixture.previous && path.is_dir())
        .unwrap();
    assert!(read_marker(&staged).is_err());
    assert_eq!(
        fs::read(staged.join(&fixture.recording).join(TRACK))?,
        &AUDIO[..65536]
    );
    let abandoned = snapshot(&staged)?;
    assert_ne!(fixture.retry_and_return(&source)?, staged);
    assert_eq!(snapshot(&staged)?, abandoned);
    assert_eq!(snapshot(&fixture.source)?, electron);
    assert_eq!(snapshot(&fixture.previous)?, previous);
    Ok(())
}

#[test]
fn missing_source_does_not_change_profile_and_return_refuses_missing_previous() -> Result<()> {
    let fixture = Fixture::new(false)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    let electron = snapshot(&fixture.source)?;
    let before = snapshot(&fixture.profile)?;
    let away = fixture.source.with_file_name("Electron unavailable");
    fs::rename(&fixture.source, &away)?;
    let prior = fixture.prior_writer()?;
    assert!(
        prior
            .import_library_copy(&fixture.profile, &source, None)
            .is_err()
    );
    assert_eq!(snapshot(&fixture.profile)?, before);
    fs::rename(away, &fixture.source)?;
    assert_eq!(snapshot(&fixture.source)?, electron);
    prior.import_library_copy(&fixture.profile, &source, None)?;
    drop(prior);
    let copied = library_location(&fixture.profile, None)?;
    let writer = fixture.copy_writer(&copied)?;
    let before_return = snapshot(&fixture.profile)?;
    let away = fixture.previous.with_file_name("Previous unavailable");
    fs::rename(&fixture.previous, &away)?;
    assert!(matches!(
        writer.activate_previous_library(&fixture.profile, &fixture.previous),
        Err(Error::Changed)
    ));
    assert_eq!(library_location(&fixture.profile, None)?, copied);
    fs::rename(away, &fixture.previous)?;
    assert_eq!(snapshot(&fixture.profile)?, before_return);
    writer.activate_previous_library(&fixture.profile, &fixture.previous)?;
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    assert_eq!(snapshot(&fixture.source)?, electron);
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn with_blocked_pointer<T>(pointer: &Path, operation: impl FnOnce() -> T) -> Result<T> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share reads but prevent the atomic rename from replacing the pointer.
        let _handle = fs::File::options().read(true).share_mode(1).open(pointer)?;
        Ok(operation())
    }
    #[cfg(target_os = "macos")]
    {
        let flags = |value| -> Result<()> {
            let status = Command::new("/usr/bin/chflags")
                .arg(value)
                .arg(pointer)
                .status()?;
            if status.success() {
                return Ok(());
            }
            Err(std::io::Error::other(format!("chflags {value}: {status}")).into())
        };
        // The parent directory remains writable, so staging and cleanup can run.
        flags("uchg")?;
        let result = operation();
        flags("nouchg")?;
        Ok(result)
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn rejected_pointer_replace_keeps_the_active_library_during_import_and_return() -> Result<()> {
    let fixture = Fixture::new(false)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    let electron = snapshot(&fixture.source)?;
    let before = snapshot(&fixture.profile)?;
    let pointer = fixture.profile.join(super::super::POINTER);
    let prior = fixture.prior_writer()?;
    let result = with_blocked_pointer(&pointer, || {
        prior.import_library_copy(&fixture.profile, &source, None)
    })?;
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(snapshot(&fixture.profile)?, before);
    assert_eq!(fs::read_dir(&fixture.profile)?.count(), 2);
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    prior.import_library_copy(&fixture.profile, &source, None)?;
    drop(prior);

    let copied = library_location(&fixture.profile, None)?;
    let writer = fixture.copy_writer(&copied)?;
    let before_return = snapshot(&fixture.profile)?;
    let result = with_blocked_pointer(&pointer, || {
        writer.activate_previous_library(&fixture.profile, &fixture.previous)
    })?;
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(snapshot(&fixture.profile)?, before_return);
    assert_eq!(library_location(&fixture.profile, None)?, copied);
    writer.activate_previous_library(&fixture.profile, &fixture.previous)?;
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    assert_eq!(snapshot(&fixture.source)?, electron);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn return_refuses_a_readable_but_unwritable_previous_library() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new(false)?;
    let source = ImportSource::from_folder(&fixture.source)?;
    let prior = fixture.prior_writer()?;
    prior.import_library_copy(&fixture.profile, &source, None)?;
    drop(prior);
    let copied = library_location(&fixture.profile, None)?;
    let writer = fixture.copy_writer(&copied)?;
    let before = snapshot(&fixture.profile)?;
    let permissions = fs::metadata(&fixture.previous)?.permissions();
    fs::set_permissions(&fixture.previous, fs::Permissions::from_mode(0o500))?;
    let result = writer.activate_previous_library(&fixture.profile, &fixture.previous);
    fs::set_permissions(&fixture.previous, permissions)?;
    assert!(
        matches!(&result, Err(Error::Io(e)) if e.kind() == ErrorKind::PermissionDenied),
        "result={result:?}, active={:?}",
        library_location(&fixture.profile, None)
    );
    assert_eq!(snapshot(&fixture.profile)?, before);
    writer.activate_previous_library(&fixture.profile, &fixture.previous)?;
    assert_eq!(library_location(&fixture.profile, None)?, fixture.previous);
    Ok(())
}

#[test]
fn reconnect_draft_keeps_only_valid_addresses_and_never_activates_sync() -> Result<()> {
    let mut source = json!({
        "syncProvider":"cloudflare", "repo":"test-id", "autoSync":true, "syncMinutes":10,
        "syncEndpoint":"https://worker.example.org/", "keys":{"token":"DO_NOT_COPY"},
        "encrypted":true, "audio":true
    });
    let copy = import_settings(&json!({}), &source, true)?;
    assert_eq!(
        copy["importedArchive"],
        json!({
            "syncProvider":"cloudflare", "repo":"test-id", "syncMinutes":10,
            "syncEndpoint":"https://worker.example.org", "encrypted":true, "audio":true
        })
    );
    assert_eq!(copy["repo"], "");
    assert_eq!(copy["autoSync"], false);
    assert!(!copy.to_string().contains("DO_NOT_COPY"));
    source["syncEndpoint"] = "https://worker.example.org/?token=DO_NOT_COPY".into();
    assert!(archive_draft(&source).is_none());
    source["syncProvider"] = "github".into();
    source["repo"] = "https://github.com/Test/Fixture.git?token=DO_NOT_COPY".into();
    let fields = archive_draft(&source).unwrap();
    assert_eq!(fields["repo"], "test/fixture");
    assert!(!fields.to_string().contains("DO_NOT_COPY"));
    Ok(())
}

#[cfg(feature = "test-channel")]
#[test]
fn legacy_copy_and_repeated_import_keep_test_reachable() -> Result<()> {
    let f = Fixture::new(false)?;
    let source = ImportSource::from_folder(&f.source)?;
    f.prior_writer()?
        .import_library_copy(&f.profile, &source, None)?;
    let first = library_location(&f.profile, None)?;
    let pointer = f.profile.join(super::super::POINTER);
    let mut legacy: Value = serde_json::from_slice(&fs::read(&pointer)?)?;
    legacy.as_object_mut().unwrap().remove("imported");
    fs::write(&pointer, serde_json::to_vec(&legacy)?)?;
    assert_eq!(
        Library::test_workspace(&f.profile)?,
        (true, Some(f.previous.clone()))
    );
    f.copy_writer(&first)?
        .import_library_copy(&f.profile, &source, None)?;
    let second = library_location(&f.profile, None)?;
    assert_eq!(Library::previous_library(&f.profile)?, Some(first.clone()));
    assert_eq!(
        Library::test_workspace(&f.profile)?,
        (true, Some(f.previous.clone()))
    );
    Library::restore_previous_library(&f.profile, &f.previous)?;
    assert_eq!(library_location(&f.profile, None)?, f.previous);
    assert_eq!(
        Library::test_workspace(&f.profile)?,
        (false, Some(second.clone()))
    );
    Library::restore_previous_library(&f.profile, &second)?;
    assert_eq!(library_location(&f.profile, None)?, second);
    assert!(first.is_dir());
    Ok(())
}

#[cfg(feature = "test-channel")]
#[test]
fn returning_from_original_rolls_back_if_the_preview_marker_is_unavailable() -> Result<()> {
    let f = Fixture::new(false)?;
    let source = ImportSource::from_folder(&f.source)?;
    f.prior_writer()?
        .import_library_copy(&f.profile, &source, None)?;
    let pointer = f.profile.join(super::super::POINTER);
    let before = fs::read(&pointer)?;
    // Simulate an unusable marker without depending on OS permissions.
    fs::create_dir(f.profile.join("preview-library"))?;
    assert!(Library::leave_original(&f.profile, &f.source, false).is_err());
    assert_eq!(fs::read(&pointer)?, before);
    Ok(())
}

#[cfg(feature = "test-channel")]
#[test]
fn importing_again_from_test_keeps_edits_to_the_first_copy_reachable() -> Result<()> {
    let f = Fixture::new(false)?;
    let source = ImportSource::from_folder(&f.source)?;
    let first = f.retry_and_return(&source)?;
    f.prior_writer()?
        .import_library_copy(&f.profile, &source, None)?;
    let second = library_location(&f.profile, None)?;
    assert_eq!(
        Library::library_history(&f.profile)?,
        vec![f.previous.clone(), first.clone()]
    );
    Library::restore_previous_library(&f.profile, &first)?;
    let copy = Library::open(&first)?;
    assert_eq!(copy.get(&f.recording).unwrap().notes, "Only in the copy");
    assert_eq!(
        Library::library_history(&f.profile)?,
        vec![second, f.previous.clone()]
    );
    assert_eq!(
        Library::test_workspace(&f.profile)?,
        (true, Some(f.previous.clone()))
    );
    Ok(())
}

#[test]
fn redirected_documents_import_checks_copy_before_switch_and_keeps_history() -> Result<()> {
    for protected in [false, true] {
        let f = Fixture::new(protected)?;
        let docs = f._temp.path().join("Redirected Documents");
        fs::create_dir(&docs)?;
        let source = ImportSource::from_folder(&f.source)?.into_documents(docs.clone());
        let original = snapshot(&f.source)?;
        let writer = f.prior_writer()?;
        let failed = writer.import_library_copy_using(
            &f.profile,
            &source,
            ImportAccess::Manual(f.password()),
            writer.settings(),
            |input, output| {
                if input.metadata()?.len() < AUDIO.len() as u64 {
                    return copy_digest(input, output);
                }
                write_partial_track(input, output)?;
                Err(std::io::Error::from(ErrorKind::StorageFull).into())
            },
        );
        assert!(matches!(failed, Err(Error::Io(_))));
        assert_eq!(library_location(&f.profile, None)?, f.previous);
        assert!(super::super::empty(&docs)?);
        if protected {
            assert!(
                writer
                    .import_library_copy(&f.profile, &source, Some("wrong"))
                    .is_err()
            );
            assert!(super::super::empty(&docs)?);
        }
        writer.import_at_setup(&f.profile, &source, f.password(), &json!({}))?;
        let first = docs.join("Resona");
        assert_eq!(library_location(&f.profile, None)?, first);
        assert!(
            writer
                .import_library_copy(&f.profile, &source, f.password())
                .is_err()
        );
        assert_eq!(fs::read_dir(&docs)?.count(), 1);
        drop(writer);
        let mut copy = f.copy_writer(&first)?;
        assert_eq!(copy.read_audio(&f.recording, TRACK)?, AUDIO);
        assert_eq!(copy.encrypted(), protected);
        copy.upgrade_profile_import(&f.profile, || panic!("already in Documents"))?;
        copy.activate_previous_library(&f.profile, &f.previous)?;
        drop(copy);
        let second = f.retry_and_return(&source)?;
        assert_eq!(second, docs.join("Resona (2)"));
        assert_eq!(
            Library::library_history(&f.profile)?,
            [second, first.clone()]
        );
        assert_eq!(snapshot(&f.source)?, original);
        Library::restore_previous_library(&f.profile, &first)?;
        assert_eq!(library_location(&f.profile, None)?, first);
    }
    Ok(())
}

#[test]
fn upgrade_existing_profile_import_after_unlock_is_idempotent() -> Result<()> {
    for protected in [false, true] {
        let f = Fixture::new(protected)?;
        let docs = f._temp.path().join("OneDrive/Документы");
        fs::create_dir_all(docs.join("Resona"))?;
        fs::write(docs.join("Resona/user.txt"), b"keep")?;
        let source = ImportSource::from_folder(&f.source)?;
        f.prior_writer()?
            .import_library_copy(&f.profile, &source, f.password())?;
        let legacy = library_location(&f.profile, Some(&docs))?;
        assert_eq!(legacy.parent(), Some(f.profile.as_path()));
        let mut current = f.copy_writer(&legacy)?;
        current.update(&f.recording, json!({"notes":"Newer local edit"}))?;
        let before = snapshot(&legacy)?;
        let pointer = f.profile.join(super::super::POINTER);
        if !protected {
            let mut location: Value = serde_json::from_slice(&fs::read(&pointer)?)?;
            location.as_object_mut().unwrap().remove("imported");
            fs::write(&pointer, serde_json::to_vec(&location)?)?;
        }
        let saved = fs::read(&pointer)?;
        assert!(current.upgrade_profile_import(&f.profile, || None).is_err());
        assert!(
            current
                .upgrade_profile_import(&f.profile, || Some(legacy.clone()))
                .is_err()
        );
        assert_eq!(fs::read(&pointer)?, saved);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let blocked = fs::File::options()
                .read(true)
                .share_mode(1)
                .open(&pointer)?;
            assert!(
                current
                    .upgrade_profile_import(&f.profile, || Some(docs.clone()))
                    .is_err()
            );
            assert_eq!(fs::read(&pointer)?, saved);
            assert!(!docs.join("Resona (2)").exists());
            drop(blocked);
        }
        let progress = std::sync::Mutex::new(Vec::new());
        current.upgrade_profile_import_with_progress(
            &f.profile,
            || Some(docs.clone()),
            |done, total| progress.lock().unwrap().push((done, total)),
        )?;
        let progress = progress.into_inner().unwrap();
        let total = progress[0].1;
        assert!(total > 0);
        assert_eq!(
            progress,
            (0..=total).map(|i| (i, total)).collect::<Vec<_>>()
        );
        let path = docs.join("Resona (2)");
        assert_eq!(current.root(), path);
        assert_eq!(snapshot(&legacy)?, before);
        assert_eq!(snapshot(&path)?, before);
        assert_eq!(fs::read(docs.join("Resona/user.txt"))?, b"keep");
        assert!(Library::is_imported_copy(&f.profile)?);
        assert_eq!(Library::library_history(&f.profile)?, [f.previous.clone()]);
        drop(current);
        let mut restarted = f.copy_writer(&library_location(&f.profile, Some(&docs))?)?;
        restarted.upgrade_profile_import(&f.profile, || panic!("must not copy twice"))?;
        assert_eq!(
            restarted.get(&f.recording).unwrap().notes,
            "Newer local edit"
        );
        assert_eq!(restarted.read_audio(&f.recording, TRACK)?, AUDIO);
        assert_eq!(fs::read_dir(&docs)?.count(), 2);
        let custom = f._temp.path().join("Custom");
        let app = f._temp.path().join("App");
        fs::create_dir(&custom)?;
        fs::create_dir(&app)?;
        restarted.relocate(&f.profile, &custom, &app)?;
        restarted.upgrade_profile_import(&f.profile, || panic!("manual location"))?;
        assert_eq!(library_location(&f.profile, Some(&docs))?, custom);
    }
    Ok(())
}
