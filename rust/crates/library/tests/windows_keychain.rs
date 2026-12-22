#![cfg(windows)]
use resona_library::{Error, Keychain, Library, WindowsKeychain};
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
