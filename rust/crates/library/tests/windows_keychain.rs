#![cfg(windows)]
use resona_library::{Error, ImportSource, Keychain, Library, WindowsKeychain, library_location};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn reference(temp: &Path, action: &str) {
    let profile = temp.join("profile");
    let result = Command::new("../../../node_modules/electron/dist/electron.exe")
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--disable-gpu",
            "--disable-background-networking",
            "tests/safe-storage.cjs",
        ])
        .env("RESONA_SYNTHETIC_TEST", temp)
        .env("RESONA_SYNTHETIC_ACTION", action)
        .env("APPDATA", temp)
        .env("LOCALAPPDATA", temp)
        .env_remove("ELECTRON_RUN_AS_NODE")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "Electron fixture failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn local_import_reopens_under_the_rust_profile() -> resona_library::Result<()> {
    let dir = tempfile::tempdir()?;
    let electron = dir.path().join("Electron");
    let profile = dir.path().join("Rust");
    let source = electron.join("vault");
    let previous = profile.join("vault");
    let mut old = Library::open_writable(&source)?;
    old.remember_location(&electron)?;
    old.update_settings(json!({"uiLanguage":"ru"}))?;
    let original = WindowsKeychain::for_profile(&electron)?;
    old.enable_encryption(&original, None)?;
    let recovery = old.library_password()?;
    drop(old);
    let state = fs::read(electron.join("Local State"))?;
    let master = fs::read(source.join("master.key"))?;
    let mut current = Library::open_writable(&previous)?;
    current.remember_location(&profile)?;
    drop(current);
    let current = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    let docs = dir.path().join("Redirected Documents");
    fs::create_dir(&docs)?;
    let selected = ImportSource::from_folder(&electron)?.into_documents(docs.clone());
    let original = WindowsKeychain::for_electron_import(&electron, &selected)?;
    assert!(matches!(
        original.encrypt_string("test"),
        Err(Error::Changed)
    ));
    current.import_with_device_key(&profile, &selected, None, &original, |_| {
        Ok(Box::new(WindowsKeychain::for_profile(&profile)?))
    })?;
    drop(current);
    let root = library_location(&profile, None)?;
    assert_eq!(root, docs.join("Resona"));
    let copy = Library::open_with_keychain(&root, &WindowsKeychain::for_profile(&profile)?, false)?;
    assert!(copy.encrypted() && !copy.recovered());
    assert_eq!(copy.library_password()?.as_str(), recovery.as_str());
    assert_ne!(fs::read(root.join("master.key"))?, master);
    assert_eq!(fs::read(source.join("master.key"))?, master);
    assert_eq!(fs::read(electron.join("Local State"))?, state);
    Ok(())
}

#[test]
#[ignore = "Requires the original Electron runtime and Windows DPAPI"]
fn electron_and_native_keychain() -> resona_library::Result<()> {
    const SAMPLE: &str = "Resona temporary fixture 📎";
    for existing in [true, false] {
        let dir = tempfile::tempdir()?;
        let temp = dir.path();
        let profile = temp.join("profile");
        fs::create_dir(&profile)?;
        assert!(WindowsKeychain::for_profile(&profile).is_err());
        if existing {
            reference(temp, "create");
        }
        let root = profile.join("vault");
        let mut library = Library::open_writable(&root)?;
        library.remember_location(&profile)?;
        let safe = WindowsKeychain::for_profile(&profile)?;
        if existing {
            let bytes = fs::read(temp.join("synthetic.bin"))?;
            assert_eq!(safe.decrypt_string(&bytes)?, SAMPLE);
        }
        let mut envelope = safe.encrypt_string(SAMPLE)?;
        fs::write(temp.join("native.bin"), &envelope)?;
        reference(temp, "check");
        envelope[15] ^= 1;
        assert!(matches!(safe.decrypt_string(&envelope), Err(Error::Locked)));
        library.update_settings(json!({"uiLanguage":"ru"}))?;
        library.enable_encryption(&safe, None)?;
        let recovery = library.library_password()?;
        let reopened = Library::open_with_keychain(&root, &safe, false)?;
        assert_eq!(reopened.settings()["uiLanguage"], "ru");
        fs::write(profile.join("Local State"), b"{}")?;
        assert!(matches!(safe.encrypt_string(SAMPLE), Err(Error::Locked)));
        assert_eq!(fs::read(profile.join("Local State"))?, b"{}");
        assert!(matches!(
            Library::open_with_keychain(&root, &safe, false),
            Err(Error::Locked)
        ));
        assert!(matches!(
            Library::open_writable_with_password(&root, "wrong"),
            Err(Error::Authentication)
        ));
        assert_eq!(fs::read(profile.join("Local State"))?, b"{}");
        let mut recovered = Library::open_writable_with_password(&root, &recovery)?;
        WindowsKeychain::remember_unlocked(&profile, &mut recovered)?;
        assert_eq!(
            Library::open_with_keychain(&root, &safe, false)?.settings()["uiLanguage"],
            "ru"
        );
    }
    Ok(())
}
