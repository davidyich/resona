use super::*;
use crate::{Language, Phase, profile::PRODUCT};
use resona_library::Entry;
use serde_json::json;

fn load(root: &Path) -> Result<Profile> {
    Profile::load_with_args([
        format!("--user-data-dir={}", root.join(PRODUCT).display()),
        "--lang=en".into(),
    ])
}

fn initialized(root: &Path) -> Result<Profile> {
    let mut profile = load(root)?;
    profile.initialize(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"cliEnabled":false,"theme":"dark"}),Language::En)?;
    let mut entry = Entry::new("note", "A");
    entry.status = "ready".to_owned();
    profile.library.put(entry)?;
    fs::create_dir_all(profile.models())?;
    fs::write(profile.models().join("model.bin"), b"fixture")?;
    fs::write(profile.path().join("tasks-view.json"), b"list")?;
    fs::write(profile.path().join("setupGuide.json"), b"resume")?;
    fs::write(profile.path().join(crate::models::DICTATION_HINT), b"")?;
    fs::write(profile.path().join("personal.txt"), b"not managed")?;
    fs::write(profile.library.root().join("import.wav"), b"not managed")?;
    #[cfg(feature = "test-channel")]
    fs::write(profile.path().join("test-update-access"), b"test")?;
    Ok(profile)
}

#[test]
fn reset_stages_managed_files_and_reopens_at_welcome() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut profile = initialized(dir.path())?;
    let target = Target::new(&profile, Action::All)?;
    super::super::prepare_reset(&profile)?;
    let mut writer = profile.library.take_writer()?;
    target.erase(&mut writer)?;
    assert!(!writer.is_writable());
    drop(writer);
    for name in
        PROFILE_FILES
            .into_iter()
            .chain(["models", "library-location.json", "test-update-access"])
    {
        assert!(!profile.path().join(name).exists(), "{name}");
    }
    assert_eq!(
        fs::read(profile.path().join("personal.txt"))?,
        b"not managed"
    );
    assert_eq!(
        fs::read(profile.library.root().join("import.wav"))?,
        b"not managed"
    );
    drop(profile);
    let next = load(dir.path())?;
    assert_eq!(next.phase, Phase::Welcome);
    assert!(next.library.entries().is_empty());
    assert_ne!(next.library.settings()["theme"], "dark");
    Ok(())
}

#[test]
fn stale_pointer_rolls_back_profile_and_leaves_library_writable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut profile = initialized(dir.path())?;
    let target = Target::new(&profile, Action::All)?;
    let pointer = profile.path().join("library-location.json");
    let bytes = fs::read(&pointer)?;
    fs::write(&pointer, b"{}")?;
    let mut writer = profile.library.take_writer()?;
    assert!(target.erase(&mut writer).is_err());
    assert!(writer.is_writable());
    assert_eq!(writer.entries().len(), 1);
    assert!(profile.models().join("model.bin").exists());
    for name in PROFILE_FILES {
        assert!(profile.path().join(name).is_file());
    }
    fs::write(pointer, bytes)?;
    drop(writer);
    drop(profile);
    let next = load(dir.path())?;
    assert_eq!(next.phase, Phase::Library);
    assert_eq!(next.library.entries().len(), 1);
    Ok(())
}

#[test]
fn trash_only_accepts_current_model_directory_and_preserves_recordings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let profile = initialized(dir.path())?;
    let original = Target::new(&profile, Action::Models)?;
    let mut wrong = original.clone();
    wrong.models = profile.library.root().to_path_buf();
    assert!(wrong.recycle(|_| panic!("wrong target")).is_err());
    wrong = original.clone();
    wrong.library = original.models.clone();
    assert!(wrong.recycle(|_| panic!("nested data")).is_err());
    let trash = dir.path().join("trash");
    assert!(
        original
            .recycle(|_| Err(io::Error::other("refused")))
            .is_err()
    );
    assert!(profile.models().join("model.bin").exists());
    original.recycle(|p| fs::rename(p, &trash))?;
    assert!(trash.join("model.bin").exists());
    assert!(!profile.models().exists());
    original.recycle(|_| panic!("already removed"))?;
    fs::write(profile.models(), b"not a directory")?;
    assert!(
        original
            .recycle(|_| panic!("file instead of directory"))
            .is_err()
    );
    assert!(profile.path().join(MARKER).exists());
    drop(profile);
    let profile = load(dir.path())?;
    assert_eq!(profile.library.entries().len(), 1);
    assert_eq!(profile.library.settings()["theme"], "dark");
    Ok(())
}

#[test]
fn only_expected_bundle_may_be_recycled_outside_library_and_profile() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let profile = initialized(dir.path())?;
    assert!(Target::new(&profile, Action::Application).is_err());
    let applications = dir.path().join("Applications");
    let app = applications.join("Resona.app");
    let executable = app.join("Contents/MacOS/Resona");
    fs::create_dir_all(executable.parent().unwrap())?;
    fs::write(&executable, b"fake executable")?;
    let bundle = Bundle {
        applications,
        executable,
    };
    let mut target = Target::new(&profile, Action::Models)?;
    assert!(bundle.check(&app, &target.library).is_err());
    assert!(bundle.check(&target.profile, &app).is_err());
    let mut other = bundle.clone();
    other.executable = app.join("Contents/MacOS/Resona Test");
    assert!(other.check(&target.profile, &target.library).is_err());
    target.bundle = Some(bundle);
    let mut calls = Vec::new();
    target.recycle(|p| {
        calls.push(p.to_owned());
        fs::rename(p, dir.path().join(format!("trash-{}", calls.len())))
    })?;
    assert_eq!(calls, [profile.models(), app]);
    assert!(!profile.path().join(MARKER).exists());
    assert_eq!(profile.library.entries().len(), 1);
    assert_eq!(profile.library.settings()["theme"], "dark");
    Ok(())
}

#[cfg(feature = "test-channel")]
#[test]
fn test_refuses_any_original_selection_even_before_relaunch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let profile = initialized(dir.path())?;
    fs::write(profile.path().join("preview-library"), b"invalid")?;
    assert!(Target::new(&profile, Action::All).is_err());
    assert!(Target::new(&profile, Action::Models).is_err());
    assert!(profile.models().join("model.bin").is_file());
    Ok(())
}

#[cfg(all(feature = "installed", not(feature = "test-channel")))]
#[test]
fn reset_after_electron_upgrade() -> Result<()> {
    use crate::profile::{FirstFrame, Launch};
    // Exercise installed routing only in a dedicated process with an empty home.
    const CHILD: &str = "RESONA_RESET_FIXTURE";
    let Some(home) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?.join("synthetic-home");
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "erase::cleanup::tests::reset_after_electron_upgrade",
                "--nocapture",
            ])
            .env_remove("RESONA_PROFILE")
            .env(CHILD, &home)
            .env("HOME", &home)
            .env("CFFIXED_USER_HOME", &home)
            .env("APPDATA", &home)
            .status()?;
        ensure!(status.success() && home.join("reset-verified").is_file());
        return Ok(());
    };
    ensure!(
        home.is_absolute()
            && home
                .file_name()
                .is_some_and(|name| name == "synthetic-home")
    );
    for key in ["APPDATA", "HOME", "CFFIXED_USER_HOME"] {
        ensure!(std::env::var_os(key).as_deref() == Some(home.as_os_str()));
    }
    ensure!(std::env::var_os("RESONA_PROFILE").is_none());
    fs::create_dir(&home)?;
    let base = if cfg!(windows) {
        home.clone()
    } else {
        home.join("Library/Application Support")
    };
    let old = base.join("Resona");
    let native = base.join("Resona GPUI/Resona");
    drop(initialized(&base)?);
    let mut launch = Launch::parse([])?;
    assert_eq!(launch.first_frame()?, FirstFrame::Opening);
    let mut profile = Profile::open(launch, None)?;
    assert_eq!(profile.path(), old);
    assert_eq!(profile.phase, Phase::Library);
    assert!(native.join("electron-active").is_file());
    // Target::new only accepts explicit test fixtures in test binaries.
    profile.explicit_profile = true;
    let selector = native.join("electron-active");
    let pointer = old.join("library-location.json");
    let saved = fs::read(&pointer)?;
    // Cancel before commit. A stale pointer during erase must roll back.
    drop(Target::new(&profile, Action::All)?);
    let stale = Target::new(&profile, Action::All)?;
    fs::write(&pointer, b"{}")?;
    let mut writer = profile.library.take_writer()?;
    assert!(stale.erase(&mut writer).is_err());
    assert!(writer.is_writable());
    drop(writer);
    drop(profile);
    assert_eq!(fs::read(&selector)?, b"Resona");
    assert!(Launch::parse([])?.first_frame().is_err());
    fs::remove_file(&pointer)?;
    assert!(Launch::parse([])?.first_frame().is_err());
    assert!(!native.join("vault").exists());
    fs::write(&pointer, saved)?;
    fs::rename(old.join("vault"), old.join("offline"))?;
    assert!(Launch::parse([])?.first_frame().is_err());
    assert!(!old.join("vault").exists());
    fs::rename(old.join("offline"), old.join("vault"))?;
    let mut retry = Launch::parse([])?;
    assert_eq!(retry.first_frame()?, FirstFrame::Opening);
    let mut profile = Profile::open(retry, None)?;
    assert_eq!(profile.library.entries().len(), 1);
    assert!(profile.models().join("model.bin").exists());
    profile.explicit_profile = true;
    let target = Target::new(&profile, Action::All)?;
    super::super::prepare_reset(&profile)?;
    let mut writer = profile.library.take_writer()?;
    target.erase(&mut writer)?;
    drop(writer);
    drop(profile);
    assert!(!old.join("library-location.json").exists());
    assert_eq!(fs::read(old.join("vault/import.wav"))?, b"not managed");
    assert_eq!(fs::read(old.join("personal.txt"))?, b"not managed");
    for _ in 0..2 {
        assert_eq!(Launch::parse([])?.first_frame()?, FirstFrame::Welcome);
    }
    assert!(!old.join("library-location.json").exists());
    fs::write(home.join("reset-verified"), b"ok")?;
    Ok(())
}
