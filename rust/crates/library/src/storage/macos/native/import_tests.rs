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
    let source_safe = scoped(&source_profile, &source_keychain)?;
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
    let mut import_safe = scoped(&source_profile, &source_keychain)?;
    import_safe.binding = KeychainRoot::Original(source.clone());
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
