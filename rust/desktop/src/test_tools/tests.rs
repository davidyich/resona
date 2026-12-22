use super::{Access, Action, Origin, Workspace, access, apply};
use crate::{Language, Phase, Profile};
use anyhow::{Result, ensure};
use resona_library::{Entry, Library};
use serde_json::json;
use std::{fs, path::Path};

const ALLOWED: Origin = Origin {
    library: true,
    focused: true,
    confirmed: true,
    dirty: false,
    working: false,
};

fn load(root: &Path) -> Result<Profile> {
    Profile::load_with_args([
        format!("--user-data-dir={}", root.join("Resona Test").display()),
        "--lang=en".into(),
    ])
}
fn initialized(root: &Path) -> Result<Profile> {
    let mut profile = load(root)?;
    profile.initialize(json!({"uiLanguage":"en","listen":false,"onboarded":true,"modelsReviewed":true,"cliEnabled":false,"theme":"dark","dictation":"gigaam4","meeting":"whisper","autoTranscribe":true}),Language::En)?;
    Ok(profile)
}

#[test]
fn confirmation_origin_idle_and_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = initialized(dir.path())?;
    ensure!(app.custom());
    let mut entry = Entry::new("note", "A");
    entry.status = "ready".to_owned();
    app.library.put(entry)?;
    fs::create_dir_all(app.models())?;
    fs::write(app.models().join("fixture"), b"model")?;
    fs::write(app.path().join("setupGuide.json"), b"resume")?;
    fs::write(app.path().join("test-update-access"), b"sealed")?;
    for action in [Action::Onboarding, Action::Reset] {
        for denied in [
            Origin {
                library: false,
                ..ALLOWED
            },
            Origin {
                focused: false,
                ..ALLOWED
            },
            Origin {
                confirmed: false,
                ..ALLOWED
            },
            Origin {
                dirty: true,
                ..ALLOWED
            },
            Origin {
                working: true,
                ..ALLOWED
            },
        ] {
            assert!(apply(&mut app, action, denied, "").is_err());
        }
    }
    assert!(
        apply(
            &mut app,
            Action::Clear,
            Origin {
                library: false,
                ..ALLOWED
            },
            ""
        )
        .is_err()
    );
    apply(&mut app, Action::Onboarding, ALLOWED, "")?;
    drop(app);
    let mut app = load(dir.path())?;
    assert_eq!(app.phase, Phase::Welcome);
    assert_eq!(app.library.settings()["modelsReviewed"], false);
    assert_eq!(app.library.entries().len(), 1);
    assert!(app.models().join("fixture").exists());
    assert!(Access::new(&app).saved());
    assert!(!app.path().join("setupGuide.json").exists());
    assert!(apply(&mut app, Action::Reset, ALLOWED, "").is_err());
    app.initialize(
        json!({"onboarded":true,"modelsReviewed":true}),
        Language::En,
    )?;
    assert_eq!(app.library.settings()["dictation"], "gigaam4");
    assert_eq!(app.library.settings()["theme"], "dark");
    apply(&mut app, Action::Reset, ALLOWED, "")?;
    assert!(!Access::new(&app).saved());
    assert!(app.models().join("fixture").exists());
    Ok(())
}

#[test]
fn competing_original_switch_and_return() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut app = initialized(root)?;
    let adjacent = app.original_profile()?;
    fs::create_dir(&adjacent)?;
    let mut source = Library::open_writable(adjacent.join("vault"))?;
    source.remember_location(&adjacent)?;
    source.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoSync":true,"uiLanguage":"ru","theme":"light","keys":{"token":"synthetic"}}))?;
    drop(source);
    let lease = fs::File::create(adjacent.join("native.lock"))?;
    lease.try_lock()?;
    apply(&mut app, Action::Switch(Workspace::Original), ALLOWED, "")?;
    drop(app);
    let mut preview = load(root)?;
    ensure!(
        preview.using_original() && preview.library.is_preview(),
        "wrong workspace"
    );
    assert_eq!(preview.library.settings()["autoSync"], false);
    assert_eq!(preview.library.settings()["keys"]["token"], "");
    for action in [Action::Onboarding, Action::Reset] {
        assert!(apply(&mut preview, action, ALLOWED, "").is_err());
    }
    preview.library.update_settings(json!({"theme":"dark"}))?;
    drop(preview);
    drop(lease);
    let mut writer = load(root)?;
    ensure!(writer.using_original() && !writer.library.is_preview());
    ensure!(adjacent.join("resona-test-writer").is_file());
    assert_eq!(writer.library.settings()["theme"], "light");
    assert!(apply(&mut writer, Action::Reset, ALLOWED, "").is_err());
    let secondary = fs::File::open(adjacent.join("native.lock"))?;
    secondary.try_lock()?;
    assert!(writer.yielding());
    drop(writer);
    ensure!(!adjacent.join("resona-test-writer").exists());
    let mut preview = load(root)?;
    ensure!(preview.library.is_preview());
    apply(&mut preview, Action::Switch(Workspace::Test), ALLOWED, "")?;
    drop(preview);
    let test = load(root)?;
    ensure!(!test.using_original() && test.library.settings()["theme"] == "dark");
    assert_eq!(
        Library::open(adjacent.join("vault"))?.settings()["theme"],
        "light"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn original_password_unlock_is_bound_to_test_profile_and_authenticated_source() -> Result<()> {
    use crate::profile::Launch;
    use resona_library::{Keychain, WindowsKeychain};
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir()?;
    let test = initialized(dir.path())?;
    let test_path = test.path().to_owned();
    let adjacent = test.original_profile()?;
    fs::create_dir(&adjacent)?;
    let original = adjacent.join("vault");
    let mut source = Library::open_writable(&original)?;
    source.remember_location(&adjacent)?;
    source.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoSync":true,"uiLanguage":"ru","theme":"light"}))?;
    let primary = WindowsKeychain::for_profile(&adjacent)?;
    source.enable_encryption(&primary, None)?;
    let password = source.library_password()?;
    let master = fs::read(original.join("master.key"))?;
    let settings = fs::read(original.join("settings.box"))?;
    let competing = fs::File::create(adjacent.join("native.lock"))?;
    competing.try_lock()?;
    test.select_workspace(true)?;
    drop(test);
    let request = Launch::parse([format!("--user-data-dir={}", test_path.display())])?;
    ensure!(request.selected_original());
    for pass in [None, Some("incorrect")] {
        ensure!(
            Profile::open(request.clone(), pass).is_err(),
            "used source profile credentials"
        );
    }
    let mut preview = Profile::open(request.clone(), Some(&password))?;
    ensure!(
        preview.using_original() && preview.library.is_preview() && preview.library.encrypted()
    );
    ensure!(!preview.library.recovered() && preview.lang == Language::Ru);
    preview
        .library
        .update_settings(json!({"theme":"dark","fixture":"private-overlay"}))?;
    let encrypted = fs::read(preview.library.root().join("settings.box"))?;
    ensure!(
        !encrypted.windows(15).any(|s| s == b"private-overlay")
            && !preview.library.root().join("settings.json").exists()
    );
    drop(preview);
    let identity = hex::encode(Sha256::digest(original.to_str().unwrap().as_bytes()));
    let cache = test_path.join("unlocks").join(identity);
    let envelope = fs::read(&cache)?;
    ensure!(
        envelope.starts_with(b"v10")
            && !envelope
                .windows(password.len())
                .any(|s| s == password.as_bytes())
    );
    let safe = WindowsKeychain::for_profile(&test_path)?;
    let payload: serde_json::Value = serde_json::from_str(&safe.decrypt_string(&envelope)?)?;
    let mut digest = Sha256::new();
    for name in [".resona-library", "master.key", ".resona-recovery"] {
        digest.update(name);
        if original.join(name).exists() {
            digest.update(fs::read(original.join(name))?);
        }
    }
    ensure!(
        payload["fingerprint"] == hex::encode(digest.finalize())
            && payload["key"] == password.as_str()
    );
    ensure!(Profile::open(request.clone(), Some("wrong")).is_err());
    ensure!(fs::read(&cache)? == envelope);
    let fresh = Profile::open(request.clone(), None)?;
    ensure!(fresh.library.settings()["fixture"] == "private-overlay");
    drop(fresh);
    ensure!(
        fs::read(original.join("settings.box"))? == settings
            && fs::read(original.join("master.key"))? == master
    );
    fs::write(&cache, b"corrupt")?;
    ensure!(Profile::open(request.clone(), None).is_err());
    drop(Profile::open(request.clone(), Some(&password))?);
    source.enable_encryption(&primary, None)?;
    ensure!(fs::read(original.join("master.key"))? != master);
    ensure!(
        Profile::open(request.clone(), None).is_err(),
        "changed master accepted old cache"
    );
    drop(Profile::open(request.clone(), Some(&password))?);
    drop(source);
    drop(competing);
    let full = Profile::open(request.clone(), None)?;
    ensure!(full.using_original() && !full.library.is_preview() && full.library.is_writable());
    ensure!(
        full.library.settings()["fixture"].is_null() && full.library.settings()["theme"] == "light"
    );
    drop(full);
    fs::write(&cache, b"invalid")?;
    ensure!(Profile::open(request.clone(), None).is_err());
    ensure!(!adjacent.join("resona-test-writer").exists());
    let mut back = request;
    back.first_frame()?;
    back.return_to_test()?;
    let local = Profile::open(back, None)?;
    ensure!(!local.using_original() && !test_path.join("preview-library").exists());
    ensure!(
        local.library.settings()["theme"] == "dark"
            && local.library.settings()["fixture"].is_null()
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn seal_migrate_replace_and_clear_in_private_test_directory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = initialized(dir.path())?;
    let bound = resona_library::WindowsKeychain::for_profile(app.path())?;
    let access = Access::new(&app);
    apply(&mut app, Action::Save, ALLOWED, "first-synthetic")?;
    assert_eq!(
        super::update_token(&app)?.as_deref(),
        Some("first-synthetic")
    );
    let encrypted = fs::read(&access.file)?;
    assert!(
        encrypted.starts_with(b"v10") && !encrypted.windows(15).any(|s| s == b"first-synthetic")
    );
    let moved = Access::at(app.path(), &dir.path().join("Resona Test Access"));
    assert_eq!(moved.token(&bound)?.as_deref(), Some("first-synthetic"));
    assert_eq!(fs::read(&moved.file)?, encrypted);
    assert!(!access.saved());
    assert!(moved.save("two words", &bound).is_err());
    assert!(moved.save(&"a".repeat(1025), &bound).is_err());
    fs::write(&access.file, b"legacy")?;
    moved.save("second-synthetic", &bound)?;
    assert!(!access.saved());
    assert_eq!(moved.token(&bound)?.as_deref(), Some("second-synthetic"));
    fs::write(&access.file, b"legacy")?;
    moved.clear()?;
    assert!(!moved.saved() && !access.saved());
    Ok(())
}

#[test]
fn access_reset_removes_only_marked_beta_cache_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("test-updates");
    let owned = root.join("package-ABC123");
    let other = root.join("package-XYZ123");
    fs::create_dir_all(&owned)?;
    fs::create_dir_all(&other)?;
    let asset = "Resona-Test-0.1.22-beta.16-win-x64.zip";
    fs::write(
        owned.join("package.json"),
        serde_json::to_vec(
            &json!({"owner":"resona-update-cache-v1","version":"0.1.22-beta.16","preview":true,
        "platform":"zip","checkedAt":1,"notes":"","complete":true,"asset":{"name":asset,"id":1,"digest":format!("sha256:{}","a".repeat(64)),"size":4}}),
        )?,
    )?;
    fs::write(owned.join(asset), b"data")?;
    fs::write(owned.join("unrelated"), b"x")?;
    fs::write(other.join("package.json"), b"{invalid")?;
    fs::write(other.join(asset), b"other")?;
    access::clear_cache(dir.path())?;
    assert!(!owned.join(asset).exists());
    assert_eq!(fs::read(owned.join("unrelated"))?, b"x");
    assert_eq!(fs::read(other.join(asset))?, b"other");
    Ok(())
}

#[test]
fn original_and_imported_copy_never_replace_the_test_slot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let test = initialized(root)?;
    let test_root = test.library.root().to_path_buf();
    let original = test.original_profile()?;
    fs::create_dir(&original)?;
    let mut source = Library::open_writable(original.join("vault"))?;
    source.remember_location(&original)?;
    source.update_settings(
        json!({"uiLanguage":"ru","onboarded":true,"modelsReviewed":true,"listen":false}),
    )?;
    drop(source);
    let source = resona_library::ImportSource::from_folder(&original)?;
    test.library
        .import_library_copy(test.path(), &source, None)?;
    drop(test);
    let mut copy = load(root)?;
    let copy_root = copy.library.root().to_path_buf();
    assert_eq!(Workspace::active(&copy), Workspace::Imported);
    assert_ne!(copy_root, test_root);
    for action in [Action::Onboarding, Action::Reset] {
        assert!(apply(&mut copy, action, ALLOWED, "").is_err());
    }
    assert_ne!(copy_root.canonicalize()?, source.root());
    apply(&mut copy, Action::Switch(Workspace::Original), ALLOWED, "")?;
    drop(copy);
    let mut original = load(root)?;
    assert_eq!(Workspace::active(&original), Workspace::Original);
    assert_eq!(original.library.root().canonicalize()?, source.root());
    apply(&mut original, Action::Switch(Workspace::Test), ALLOWED, "")?;
    drop(original);
    let mut test = load(root)?;
    assert_eq!(Workspace::active(&test), Workspace::Test);
    assert_eq!(test.library.root(), test_root);
    apply(&mut test, Action::Switch(Workspace::Imported), ALLOWED, "")?;
    drop(test);
    let mut copy = load(root)?;
    assert_eq!(copy.library.root(), copy_root);
    apply(&mut copy, Action::Switch(Workspace::Test), ALLOWED, "")?;
    drop(copy);
    assert_eq!(load(root)?.library.root(), test_root);
    Ok(())
}
