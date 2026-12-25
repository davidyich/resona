use super::*;
use crate::{Entry, ImportSource};
use security_framework::os::macos::keychain::CreateOptions;
use serde_json::json;
use std::fs;

const PRODUCT: &str = "Resona Test";
const PASSWORD: &str = "Synthetic Resona recovery password";
const KEYCHAIN_PASSWORD: &str = "Synthetic keychain password";

fn create_keychain(path: &Path) -> SecKeychain {
    // Security.framework leaves private file keychains out of the search list.
    // The test only opens the file by path and drops it with the temporary directory.
    let mut keychain = CreateOptions::new()
        .password(KEYCHAIN_PASSWORD)
        .create(path)
        .expect("create isolated keychain");
    keychain
        .unlock(Some(KEYCHAIN_PASSWORD))
        .expect("unlock isolated keychain");
    keychain
}

fn scoped(profile: &Path, keychain: &SecKeychain) -> Result<MacKeychain> {
    let mut safe = MacKeychain::for_profile(profile, PRODUCT)?;
    safe.keychain = Some(keychain.clone());
    Ok(safe)
}

fn writer(root: &Path, safe: &MacKeychain) -> Result<Library> {
    Library::open_exclusive(root, || Library::open_with_keychain(root, safe, true))
}

#[test]
#[ignore = "requires a local macOS file keychain session"]
fn protected_import_reopens_with_and_without_device_save() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let outside = temp.path();
    let source_profile = outside.join("Source");
    let source_root = source_profile.join("vault");
    let source_keychain = create_keychain(&outside.join("source.keychain"));
    let mut source = Library::open_writable(&source_root)?;
    source.remember_location(&source_profile)?;
    source.update_settings(json!({"theme":"dark"}))?;
    let mut note = Entry::new("note", "Synthetic source");
    note.status = "ready".into();
    note.notes = "From the protected library".into();
    let id = note.id.clone();
    source.put(note)?;
    let mut source_safe = scoped(&source_profile, &source_keychain)?;
    // Match Electron's actual service/account instead of another UUID item.
    source_safe.account = "Resona Key".into();
    source_safe.service = "Resona Safe Storage".into();
    source_safe.legacy_account = Some("Resona");
    source.enable_encryption(&source_safe, None)?;
    source.use_archive_password(PASSWORD)?;
    drop(source);
    let source_master = fs::read(source_root.join("master.key"))?;
    let source_note = fs::read(source_root.join(format!("{id}.box")))?;
    let source_settings = fs::read(source_root.join("settings.box"))?;
    let source_recovery = fs::read(source_root.join(".resona-recovery"))?;
    let source = ImportSource::from_folder(&source_profile)?;
    assert!(source.protected());

    // Separate file keychains exercise both the staging account and the
    // profile-based lookup a freshly launched Rust process will use.
    let local = outside.join("automatic");
    let previous = local.join("vault");
    let mut current = Library::open_writable(&previous)?;
    current.remember_location(&local)?;
    drop(current);
    let current = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    let local_store = create_keychain(&outside.join("automatic.keychain"));
    let mut import_safe = MacKeychain::for_electron_at(&source_profile, &source, &source_profile)?;
    import_safe.keychain = Some(source_keychain.clone());
    assert!(matches!(
        import_safe.encrypt_string("test"),
        Err(Error::Changed)
    ));
    current.import_with_device_key(&local, &source, None, &import_safe, |root| {
        let mut safe = MacKeychain::for_imported_copy(&local, root, PRODUCT)?;
        safe.keychain = Some(local_store.clone());
        Ok(Box::new(safe))
    })?;
    drop(current);
    let root = library_location(&local, None)?;
    assert_ne!(fs::read(root.join("master.key"))?, source_master);
    assert_eq!(fs::read(root.join(".resona-recovery"))?, source_recovery);
    let copy = writer(&root, &scoped(&local, &local_store)?)?;
    assert!(copy.encrypted() && !copy.recovered());
    assert_eq!(copy.get(&id).unwrap().notes, "From the protected library");
    assert_eq!(copy.library_password()?.as_str(), PASSWORD);
    drop(copy);
    assert!(Library::open_with_password(&root, PASSWORD)?.encrypted());

    for (name, remember) in [("manual", false), ("remembered", true)] {
        let profile = outside.join(name);
        let previous = profile.join("vault");
        fs::create_dir(&profile)?;
        let mut current = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
        current.remember_location(&profile)?;
        assert!(matches!(
            current.import_library_copy(&profile, &source, Some("Incorrect synthetic password")),
            Err(Error::Authentication)
        ));
        assert_eq!(library_location(&profile, None)?, previous);
        current.import_library_copy(&profile, &source, Some(PASSWORD))?;
        drop(current);
        let imported = library_location(&profile, None)?;
        assert_ne!(read_marker(&imported)?, read_marker(&source_root)?);
        assert_eq!(Library::previous_library(&profile)?, Some(previous.clone()));
        assert_eq!(fs::read(imported.join("master.key"))?, source_master);

        let keychain_path = outside.join(format!("{name}.keychain"));
        let keychain = create_keychain(&keychain_path);
        let safe = scoped(&profile, &keychain)?;
        assert!(matches!(writer(&imported, &safe), Err(Error::Locked)));
        let mut opened = Library::open_exclusive(&imported, || {
            Library::open_writable_with_password(&imported, PASSWORD)
        })?;
        assert!(opened.recovered());
        assert_eq!(opened.get(&id).unwrap().notes, "From the protected library");
        opened.update(&id, json!({"notes":"Edited in the imported copy"}))?;
        if remember {
            scoped(&profile, &keychain)?.remember(&mut opened)?;
            assert!(!opened.recovered());
        }
        let relocated = outside.join(format!("{name} relocated"));
        fs::create_dir(&relocated)?;
        let app_dir = outside.join(format!("{name} app"));
        fs::create_dir(&app_dir)?;
        assert!(opened.relocate(&profile, &relocated, &app_dir)?);
        drop(opened);
        drop(safe);
        drop(keychain);

        assert_eq!(library_location(&profile, None)?, relocated);
        let mut keychain = SecKeychain::open(&keychain_path).expect("reopen isolated keychain");
        keychain
            .unlock(Some(KEYCHAIN_PASSWORD))
            .expect("unlock reopened isolated keychain");
        let safe = scoped(&profile, &keychain)?;
        let master = fs::read(relocated.join("master.key"))?;
        let reopened = if remember {
            assert_ne!(master, source_master);
            assert!(master.starts_with(PREFIX));
            let lib = writer(&relocated, &safe)?;
            assert!(!lib.recovered());
            lib
        } else {
            assert_eq!(master, source_master);
            assert!(matches!(writer(&relocated, &safe), Err(Error::Locked)));
            let lib = Library::open_exclusive(&relocated, || {
                Library::open_writable_with_password(&relocated, PASSWORD)
            })?;
            assert!(lib.recovered());
            lib
        };
        assert_eq!(
            reopened.get(&id).unwrap().notes,
            "Edited in the imported copy"
        );
        reopened.activate_previous_library(&profile, &previous)?;
        drop(reopened);
        assert_eq!(library_location(&profile, None)?, previous);
        assert_eq!(Library::previous_library(&profile)?, Some(relocated));
        Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    }

    assert_eq!(fs::read(source_root.join("master.key"))?, source_master);
    assert_eq!(
        fs::read(source_root.join(format!("{id}.box")))?,
        source_note
    );
    assert_eq!(fs::read(source_root.join("settings.box"))?, source_settings);
    assert_eq!(
        fs::read(source_root.join(".resona-recovery"))?,
        source_recovery
    );
    assert_eq!(
        writer(&source_root, &source_safe)?.get(&id).unwrap().notes,
        "From the protected library"
    );
    Ok(())
}

#[test]
#[ignore = "requires a local macOS file keychain session"]
fn electron_uses_the_real_account_and_only_then_the_legacy_name() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let profile = temp.path().join("Electron");
    let root = profile.join("vault");
    let mut library = Library::open_writable(&root)?;
    library.remember_location(&profile)?;
    library.put(Entry::new("note", "Synthetic Electron account"))?;
    // Only the presence of a protected library is relevant to the binding here.
    fs::write(root.join("master.key"), b"synthetic opaque envelope")?;
    let source = ImportSource::from_folder(&profile)?;
    let keychain = create_keychain(&temp.path().join("accounts.keychain"));
    keychain
        .add_generic_password("Resona Safe Storage", "Resona", b"legacy secret")
        .expect("add synthetic legacy account");
    let mut safe = MacKeychain::for_electron_at(&profile, &source, &profile)?;
    safe.keychain = Some(keychain.clone());
    assert_eq!(safe.password(false)?.as_slice(), b"legacy secret");
    keychain
        .add_generic_password("Resona Safe Storage", "Resona Key", b"current secret")
        .expect("add synthetic Electron account");
    assert_eq!(safe.password(false)?.as_slice(), b"current secret");
    assert!(matches!(
        safe.encrypt_string("must never be saved"),
        Err(Error::Changed)
    ));
    // A present but unusable primary entry must not fall through to the older one.
    let bytes = super::super::encrypt(b"legacy secret", "synthetic value")?;
    assert!(matches!(safe.decrypt_string(&bytes), Err(Error::Locked)));
    assert_eq!(
        fs::read(root.join("master.key"))?,
        b"synthetic opaque envelope"
    );
    assert!(matches!(
        MacKeychain::for_electron_at(&profile, &source, &temp.path().join("Other")),
        Err(Error::Changed)
    ));
    Ok(())
}

#[test]
#[ignore = "requires a local macOS file keychain session"]
fn historical_electron_copy_opens_without_rewriting_keys_and_can_be_saved_explicitly() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let electron = temp.path().join("Electron");
    let original = electron.join("vault");
    let profile = temp.path().join("Rust");
    let previous = profile.join("vault");
    let source_store = create_keychain(&temp.path().join("electron.keychain"));
    source_store
        .add_generic_password(
            "Resona Safe Storage",
            "Resona Key",
            b"synthetic Electron password",
        )
        .expect("seed the actual Electron service/account");
    let local_store = create_keychain(&temp.path().join("native.keychain"));
    let mut old = Library::open_writable(&original)?;
    old.remember_location(&electron)?;
    old.update_settings(json!({"theme":"dark"}))?;
    let mut note = Entry::new("note", "Historical copy");
    note.notes = "Preserved from Electron".into();
    let id = note.id.clone();
    old.put(note)?;
    let mut fixture_safe = scoped(&electron, &source_store)?;
    fixture_safe.account = "Resona Key".into();
    fixture_safe.service = "Resona Safe Storage".into();
    old.enable_encryption(&fixture_safe, None)?;
    old.use_archive_password(PASSWORD)?;
    drop(old);
    let source = ImportSource::from_folder(&electron)?;
    fs::create_dir(&profile)?;
    let mut current = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    current.remember_location(&profile)?;
    current.import_library_copy(&profile, &source, Some(PASSWORD))?;
    drop(current);
    let root = library_location(&profile, None)?;
    let keys_before =
        ["master.key", ".resona-recovery"].map(|name| fs::read(root.join(name)).unwrap());
    let source_before = ["master.key", ".resona-recovery", "settings.box"]
        .map(|name| fs::read(original.join(name)).unwrap());
    let safe = scoped(&profile, &local_store)?;
    let mut copy = Library::open_exclusive(&root, || {
        assert!(matches!(
            Library::open_with_keychain(&root, &safe, true),
            Err(Error::Locked)
        ));
        MacKeychain::open_electron_copy_using(&profile, &root, &electron, &electron, |mut safe| {
            safe.keychain = Some(source_store.clone());
            safe
        })
    })?;
    assert!(copy.recovered() && copy.is_writable());
    assert_eq!(copy.get(&id).unwrap().notes, "Preserved from Electron");
    for (name, before) in ["master.key", ".resona-recovery"]
        .into_iter()
        .zip(&keys_before)
    {
        assert_eq!(&fs::read(root.join(name))?, before);
    }
    copy.update(&id, json!({"notes":"New edits in the historical copy"}))?;
    // An explicit Save on device is the only operation that installs the UUID item.
    scoped(&profile, &local_store)?.remember(&mut copy)?;
    assert!(!copy.recovered());
    drop(copy);
    assert_ne!(fs::read(root.join("master.key"))?, keys_before[0]);
    let copy = writer(&root, &scoped(&profile, &local_store)?)?;
    assert!(!copy.recovered());
    assert_eq!(
        copy.get(&id).unwrap().notes,
        "New edits in the historical copy"
    );
    drop(copy);
    for (name, before) in ["master.key", ".resona-recovery", "settings.box"]
        .into_iter()
        .zip(source_before)
    {
        assert_eq!(fs::read(original.join(name))?, before);
    }
    Ok(())
}

#[test]
#[ignore = "requires a local macOS file keychain session"]
fn historical_copy_refuses_unconfirmed_selection_and_changed_envelopes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let electron = temp.path().join("Electron");
    let original = electron.join("vault");
    let profile = temp.path().join("Rust");
    let previous = profile.join("vault");
    let source_store = create_keychain(&temp.path().join("source.keychain"));
    let mut old = Library::open_writable(&original)?;
    old.remember_location(&electron)?;
    old.put(Entry::new("note", "Synthetic fallback guards"))?;
    let mut fixture_safe = scoped(&electron, &source_store)?;
    fixture_safe.account = "Resona Key".into();
    fixture_safe.service = "Resona Safe Storage".into();
    old.enable_encryption(&fixture_safe, None)?;
    old.use_archive_password(PASSWORD)?;
    drop(old);
    fs::create_dir(&profile)?;
    let mut current = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    current.remember_location(&profile)?;
    current.import_library_copy(
        &profile,
        &ImportSource::from_folder(&electron)?,
        Some(PASSWORD),
    )?;
    drop(current);
    let root = library_location(&profile, None)?;
    let pointer = profile.join("library-location.json");
    let before = fs::read(&pointer)?;
    let reject_before_lookup = |selected: &Path, installed: &Path| {
        MacKeychain::open_electron_copy_using(&profile, selected, &electron, installed, |_| {
            panic!("an unconfirmed copy must not consult Keychain")
        })
    };
    assert!(matches!(
        reject_before_lookup(&previous, &electron),
        Err(Error::Locked)
    ));
    assert!(matches!(
        reject_before_lookup(&root, &temp.path().join("Other")),
        Err(Error::Locked)
    ));
    let mut location: serde_json::Value = serde_json::from_slice(&before)?;
    for field in ["imported", "previous"] {
        let mut changed = location.clone();
        changed[field] = if field == "imported" {
            false.into()
        } else {
            serde_json::Value::Null
        };
        fs::write(&pointer, serde_json::to_vec(&changed)?)?;
        assert!(matches!(
            reject_before_lookup(&root, &electron),
            Err(Error::Locked)
        ));
    }
    fs::write(&pointer, &before)?;
    // The old Electron pointer now targets a missing folder. The active copy
    // still has its recovery password and must not be reported as substituted.
    let moved_source = electron.join("temporarily unavailable");
    fs::rename(&original, &moved_source)?;
    assert!(matches!(
        reject_before_lookup(&root, &electron),
        Err(Error::Locked)
    ));
    let recovered = Library::open_exclusive(&root, || {
        Library::open_writable_with_password(&root, PASSWORD)
    })?;
    assert!(recovered.recovered());
    drop(recovered);
    fs::rename(&moved_source, &original)?;
    let envelope = fs::read(root.join("master.key"))?;
    fs::write(root.join("master.key"), b"unrelated opaque envelope")?;
    assert!(matches!(
        reject_before_lookup(&root, &electron),
        Err(Error::Locked)
    ));
    fs::write(root.join("master.key"), &envelope)?;
    // A missing UUID item plus an unavailable Electron item still permits password entry.
    let unavailable = create_keychain(&temp.path().join("unavailable.keychain"));
    let result = Library::open_exclusive(&root, || {
        MacKeychain::open_electron_copy_using(&profile, &root, &electron, &electron, |mut safe| {
            safe.keychain = Some(unavailable.clone());
            safe
        })
    });
    assert!(matches!(result, Err(Error::Locked)));
    let recovered = Library::open_exclusive(&root, || {
        Library::open_writable_with_password(&root, PASSWORD)
    })?;
    assert!(recovered.recovered());
    drop(recovered);
    // Simulate a selection change while a system access prompt is open.
    let result = Library::open_exclusive(&root, || {
        MacKeychain::open_electron_copy_using(&profile, &root, &electron, &electron, |mut safe| {
            safe.keychain = Some(source_store.clone());
            location["path"] = previous.to_string_lossy().as_ref().into();
            location["id"] = read_marker(&previous).unwrap().into();
            fs::write(&pointer, serde_json::to_vec(&location).unwrap()).unwrap();
            safe
        })
    });
    assert!(matches!(result, Err(Error::Changed)));
    fs::write(&pointer, &before)?;
    let result = Library::open_exclusive(&root, || {
        MacKeychain::open_electron_copy_using(&profile, &root, &electron, &electron, |mut safe| {
            safe.keychain = Some(source_store.clone());
            fs::write(original.join("master.key"), b"changed opaque envelope").unwrap();
            safe
        })
    });
    assert!(matches!(result, Err(Error::Changed)));
    assert_eq!(fs::read(root.join("master.key"))?, envelope);
    Ok(())
}

#[test]
#[ignore = "requires a local macOS file keychain session"]
fn markerless_electron_vault_keeps_its_device_key_after_restart() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let profile = tmp.path().join("Electron");
    let root = profile.join("vault");
    let keychain = create_keychain(&tmp.path().join("legacy.keychain"));
    let mut lib = Library::open_writable(&root)?;
    lib.remember_location(&profile)?;
    lib.update_settings(json!({"theme":"dark"}))?;
    let entry = Entry::new("note", "Before location markers");
    let id = entry.id.clone();
    lib.put(entry)?;
    let mut safe = scoped(&profile, &keychain)?;
    safe.account = "Resona Key".into();
    safe.service = "Resona Safe Storage".into();
    lib.enable_encryption(&safe, None)?;
    drop(lib);
    fs::remove_file(profile.join("library-location.json"))?;
    fs::remove_file(root.join(".resona-library"))?;
    let envelope = fs::read(root.join("master.key"))?;
    for _ in 0..2 {
        let source = ImportSource::from_folder(&profile)?;
        let mut safe = MacKeychain::for_electron_at(&profile, &source, &profile)?;
        safe.keychain = Some(keychain.clone());
        let mut active = writer(&root, &safe)?;
        assert!(active.get(&id).is_some());
        active.remember_location(&profile)?;
        assert_eq!(fs::read(root.join("master.key"))?, envelope);
    }
    Ok(())
}
