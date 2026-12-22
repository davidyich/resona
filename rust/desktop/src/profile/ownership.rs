//! Exclude a simultaneous Electron owner before opening any library files.
//! The Rust-only native.lock still serializes native launches while a live
//! Test owner drains writes to Original and returns its writer lease.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// β16 Test may claim a stable library without taking the stable Chromium
/// lock. Advertise the writer to old Test builds, which only check the
/// original writer marker and the Chromium-specific message window on Win32.
pub(super) struct Marker {
    path: PathBuf,
    #[cfg(windows)]
    _guard: fs::File,
}

impl Marker {
    pub(super) fn acquire(profile: &Path) -> Result<Self> {
        use std::io::Write;
        let path = profile.join("resona-test-writer");
        if let Some(meta) = crate::updates::regular(&path)? {
            ensure!(meta.is_file() && meta.len() <= 24, "Invalid library owner");
            let value = fs::read_to_string(&path)?;
            let pid = value.parse::<u32>().context("Invalid library owner")?;
            ensure!(
                pid > 0 && resona_platform::owner_exited(pid),
                "Original library in use by Resona Test"
            );
            ensure!(fs::read_to_string(&path)? == value, "Library owner changed");
            fs::remove_file(&path)?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ denies the Electron Test claim's unlink while
            // permitting owner() reads. FILE_FLAG_DELETE_ON_CLOSE also clears
            // this claim on crashes and after a failed write.
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .share_mode(1)
                .custom_flags(0x04000000)
                .open(&path)?;
            write!(&mut file, "{}", std::process::id())?;
            let marker = Self { path, _guard: file };
            ensure!(marker.current(), "Library owner changed");
            Ok(marker)
        }
        #[cfg(not(windows))]
        {
            let mut file = tempfile::NamedTempFile::new_in(profile)?;
            write!(&mut file, "{}", std::process::id())?;
            file.persist_noclobber(&path)?;
            Ok(Self { path })
        }
    }

    fn current(&self) -> bool {
        fs::read_to_string(&self.path).is_ok_and(|data| data == std::process::id().to_string())
    }
}
#[cfg(not(windows))]
impl Drop for Marker {
    fn drop(&mut self) {
        if self.current() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
pub(super) struct Lease {
    _file: std::fs::File,
}

#[cfg(windows)]
impl Lease {
    pub(super) fn acquire(profile: &Path) -> Result<Self> {
        use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
        ensure!(
            !resona_dictation::regular_instance(profile),
            "Profile in use by Resona"
        );
        let path = profile.join("lockfile");
        if let Some(meta) = crate::updates::regular(&path)? {
            ensure!(meta.is_file(), "Invalid application lock");
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .open(path)
            .context("Profile in use by Resona")?;
        ensure!(
            !resona_dictation::regular_instance(profile),
            "Profile in use by Resona"
        );
        Ok(Self { _file: file })
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::Lease;

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use std::{
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };

    #[test]
    fn different_profiles_cannot_open_a_shared_library_for_writing() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let first = tmp.path().join("one");
        let second = tmp.path().join("two");
        let shared = tmp.path().join("moved");
        fs::create_dir(&first)?;
        fs::create_dir(&second)?;
        let mut writer = resona_library::Library::open_writable(&shared)?;
        writer.remember_location(&first)?;
        writer.remember_location(&second)?;
        drop(writer);
        let open = |profile: &Path| {
            crate::Profile::load_with_args([format!("--user-data-dir={}", profile.display())])
        };
        let mut primary = open(&first)?;
        primary
            .library
            .update_settings(serde_json::json!({"theme":"light","listen":false}))?;
        let Some(error) = open(&second).err() else {
            anyhow::bail!("second writer admitted");
        };
        ensure!(
            matches!(
                error.downcast_ref::<resona_library::Error>(),
                Some(resona_library::Error::InUse)
            ),
            "unexpected failure {error:?}"
        );
        drop(primary);
        let other = open(&second)?;
        ensure!(other.library.settings()["theme"] == "light");
        Ok(())
    }

    #[test]
    fn same_profile_and_legacy_test_writer_exclude_other_launches() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let first = Lease::acquire(dir)?;
        ensure!(Lease::acquire(dir).is_err());
        drop(first);
        let marker = Marker::acquire(dir)?;
        ensure!(marker.current());
        ensure!(Marker::acquire(dir).is_err());
        ensure!(marker.current());
        drop(marker);
        let owner = dir.join("resona-test-writer");
        ensure!(!owner.exists());
        for value in [
            "".to_string(),
            "unknown".to_string(),
            std::process::id().to_string(),
        ] {
            fs::write(&owner, &value)?;
            ensure!(Marker::acquire(dir).is_err());
            ensure!(fs::read_to_string(&owner)? == value);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires local Node and the β16 source tree"]
    fn beta_test_and_native_stable_cannot_share_a_writer() -> Result<()> {
        let tmp = tempfile::Builder::new()
            .prefix("resona-electron-lock-")
            .tempdir()?;
        let dir = tmp.path();
        fs::write(dir.join("fixture"), "exclusive ownership")?;
        let launch = || {
            let mut command = Command::new("node");
            command
                .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
                .args([
                    "--import",
                    "tsx",
                    "rust/desktop/src/profile/ownership/legacy.mjs",
                ])
                .arg(dir);
            run(command, dir)
        };
        let (legacy, state) = launch()?;
        ensure!(state == "owns", "Legacy test did not claim a fresh profile");
        ensure!(
            Marker::acquire(dir).is_err(),
            "Native launch overlapped legacy writer"
        );
        finish(legacy, dir)?;
        let owner = Marker::acquire(dir)?;
        let (legacy, state) = launch()?;
        finish(legacy, dir)?;
        ensure!(
            state == "blocked" && owner.current(),
            "Legacy took over active native profile"
        );
        drop(owner);
        let (legacy, state) = launch()?;
        ensure!(state == "owns", "Legacy failed to take released profile");
        finish(legacy, dir)
    }

    struct Electron(Child);
    impl Drop for Electron {
        fn drop(&mut self) {
            if self.0.try_wait().is_ok_and(|v| v.is_none()) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }
    fn probe(dir: &Path) -> Result<(Electron, String)> {
        let checkout = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dist = checkout.join("../../node_modules/electron/dist");
        let executable = if cfg!(windows) {
            dist.join("electron.exe")
        } else {
            dist.join("Electron.app/Contents/MacOS/Electron")
        };
        let mut command = Command::new(executable);
        command
            .arg(format!("--user-data-dir={}", dir.display()))
            .args([
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-default-apps",
            ])
            .arg(checkout.join("src/profile/ownership/electron.cjs"))
            .stdin(Stdio::null())
            .env_remove("ELECTRON_RUN_AS_NODE");
        run(command, dir)
    }
    fn run(mut command: Command, dir: &Path) -> Result<(Electron, String)> {
        let state = dir.join("state");
        if state.try_exists()? {
            fs::remove_file(&state)?;
        }
        let finish = dir.join("finish");
        if finish.try_exists()? {
            fs::remove_file(finish)?;
        }
        let mut electron = Electron(command.spawn()?);
        let start = Instant::now();
        loop {
            if let Ok(value) = fs::read_to_string(&state)
                && !value.is_empty()
            {
                return Ok((electron, value));
            }
            ensure!(
                electron.0.try_wait()?.is_none(),
                "Electron exited before probing"
            );
            ensure!(
                start.elapsed() < Duration::from_secs(8),
                "No answer from Electron"
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    fn finish(mut electron: Electron, dir: &Path) -> Result<()> {
        fs::write(dir.join("finish"), b"stop")?;
        ensure!(electron.0.wait()?.success(), "Electron failed");
        Ok(())
    }

    #[test]
    #[ignore = "requires the local Electron executable and an interactive desktop"]
    fn electron_and_native_exclude_each_other() -> Result<()> {
        let tmp = tempfile::Builder::new()
            .prefix("resona-electron-lock-")
            .tempdir()?;
        let dir = tmp.path();
        fs::write(dir.join("fixture"), "exclusive ownership")?;
        let (electron, state) = probe(dir)?;
        ensure!(state == "owns", "Electron did not claim a fresh profile");
        ensure!(
            Lease::acquire(dir).is_err(),
            "Native launch overlapped Electron"
        );
        finish(electron, dir)?;
        let lease = Lease::acquire(dir)?;
        ensure!(Lease::acquire(dir).is_err());
        let (electron, state) = probe(dir)?;
        finish(electron, dir)?;
        ensure!(
            state == "blocked",
            "Electron acquired the active native profile"
        );
        drop(lease);
        let (electron, state) = probe(dir)?;
        ensure!(
            state == "owns",
            "Electron did not retake the released profile"
        );
        finish(electron, dir)?;
        Ok(())
    }
}
