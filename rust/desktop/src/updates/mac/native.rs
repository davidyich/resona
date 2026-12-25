//! Two-phase handoff between the running signed app and a short-lived child
//! of the same executable. No shell, external updater service or startup hook.
use super::super::{Entry, Job, transfer};
#[cfg(not(feature = "test-channel"))]
use super::signed_identity;
use super::{Identity, replace_and_reopen, request, same_upgrade};
use crate::profile::VERSION;
use anyhow::{Result, bail, ensure};
use gpui::AppContext as _;
use resona_platform::mac_update::{Installation, Product};
use semver::Version;
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::{Builder, TempDir};

const SWITCH: &str = "--resona-native-update";
#[cfg(feature = "test-channel")]
const PRODUCT: Product = Product::Test;
#[cfg(not(feature = "test-channel"))]
const PRODUCT: Product = Product::Stable;
#[cfg(feature = "test-channel")]
const RECEIPT: &str = "RESONA_TEST_UPDATE_RECEIPT";
#[cfg(feature = "test-channel")]
const MANUAL: &str = "RESONA_TEST_MANUAL_UPDATE";
#[cfg(not(feature = "test-channel"))]
const RECEIPT: &str = "RESONA_STABLE_UPDATE_RECEIPT";
#[cfg(not(feature = "test-channel"))]
const MANUAL: &str = "RESONA_STABLE_MANUAL_UPDATE";
// Public fingerprint from the release packager. Rotation needs a manual install.
const RELEASE_CERTIFICATE: &str = "B4912281964FA8E4BC85EF2F00C408D9BC6DFF65";
const LIMIT: Duration = Duration::from_secs(120);

fn run(cmd: &mut Command) -> Result<String> {
    // Separate temporary descriptors keep a noisy subprocess from filling a
    // pipe while we wait with a deadline. Names and output stay private.
    let mut output = tempfile::tempfile()?;
    let mut child = cmd
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin:/bin:/sbin")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success());
            break;
        }
        if start.elapsed() >= LIMIT || output.metadata()?.len() > 2 * 1024 * 1024 {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Timed out or excessive tool output");
        }
        thread::sleep(Duration::from_millis(25));
    }
    use std::io::Seek;
    ensure!(output.metadata()?.len() <= 2 * 1024 * 1024);
    output.rewind()?;
    let mut text = String::new();
    output.read_to_string(&mut text)?;
    Ok(text)
}

fn identity(app: &Path) -> Result<Identity> {
    ensure!(app.symlink_metadata()?.is_dir() && app.canonicalize()? == app);
    let executable = PRODUCT.executable(app);
    ensure!(executable.symlink_metadata()?.is_file() && executable.canonicalize()? == executable);
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app))?;

    let key = |key| {
        run(Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist")))
    };
    ensure!(key("CFBundleExecutable")?.trim() == PRODUCT.program());
    let id = key("CFBundleIdentifier")?;
    ensure!(id.trim() == crate::profile::APP_ID);
    let requirement = format!(
        r#"identifier "{}" and certificate leaf = H"{}""#,
        crate::profile::APP_ID,
        RELEASE_CERTIFICATE
    );
    let pinned = run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "-R"])
        .arg(format!("={requirement}"))
        .arg(app));
    if pinned.is_ok() {
        let signed_version = key("ResonaVersion")?;
        #[cfg(feature = "test-channel")]
        let version = super::test_version(signed_version.trim());
        #[cfg(not(feature = "test-channel"))]
        let version = {
            ensure!(signed_version.trim() == key("CFBundleShortVersionString")?.trim());
            super::stable_version(signed_version.trim())
        };
        return Ok(Identity {
            team: RELEASE_CERTIFICATE.into(),
            requirement,
            version: version.ok_or_else(|| anyhow::anyhow!("Invalid signed version"))?,
        });
    }
    #[cfg(feature = "test-channel")]
    bail!("Unexpected Resona Test signer");
    #[cfg(not(feature = "test-channel"))]
    {
        let signature = run(Command::new("/usr/bin/codesign")
            .args(["--display", "--verbose=4", "-r-"])
            .arg(app))?;
        let version = key("CFBundleShortVersionString")?;
        let assessment = run(Command::new("/usr/sbin/spctl")
            .args(["--assess", "--type", "execute", "--verbose=4"])
            .arg(app))?;
        signed_identity(&signature, id.trim(), version.trim(), &assessment)
            .ok_or_else(|| anyhow::anyhow!("Untrusted application"))
    }
}

fn upgrade(app: &Path, old: &Identity, version: &Version, running: &str) -> Result<Identity> {
    let new = identity(app)?;
    ensure!(same_upgrade(old, &new, version, running));
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R"])
        .arg(format!("={}", old.requirement))
        .arg(app))?;
    Ok(new)
}

fn installed() -> Result<(Installation, Identity)> {
    let app = Installation::current(PRODUCT)?;
    let old = identity(app.path())?;
    ensure!(old.version.to_string() == VERSION);
    Ok((app, old))
}

pub(crate) fn eligible() -> bool {
    if env::var_os(MANUAL).is_some() {
        return false;
    }
    installed().is_ok()
}

fn private_dir() -> Builder<'static, 'static> {
    let mut builder = Builder::new();
    builder.permissions(fs::Permissions::from_mode(0o700));
    builder
}

fn stage_dmg(entry: &Entry, old: &Identity, stage: &Path, job: &Job, running: &str) -> Result<()> {
    let dir = private_dir().tempdir()?;
    let mount = dir.path().canonicalize()?.join("image");
    fs::create_dir(&mount)?;
    let checked = (|| -> Result<()> {
        run(Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(entry.file()))?;
        ensure!(mount.symlink_metadata()?.dev() != dir.path().metadata()?.dev());
        job.check().map_err(|_| anyhow::anyhow!("Cancelled"))?;
        let source = mount.join(PRODUCT.bundle());
        let target = stage.join(PRODUCT.bundle());
        upgrade(&source, old, &entry.release.version, running)?;
        run(Command::new("/usr/bin/ditto").arg(source).arg(&target))?;
        transfer::quarantine(&target)
            .map_err(|_| anyhow::anyhow!("Failed to preserve quarantine"))?;
        Ok(())
    })();
    let detached = run(Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount));
    if detached.is_err()
        && !matches!((mount.symlink_metadata(),dir.path().metadata()),(Ok(m),Ok(p)) if m.is_dir()&&m.dev()==p.dev())
    {
        // Never recurse through an uncertain mount.
        let _ = dir.keep();
        bail!("Could not detach update volume");
    }
    checked?;
    detached?;
    Ok(())
}

pub(crate) struct Prepared {
    child: Child,
    stage: Option<TempDir>,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if self.stage.is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Prepared {
    pub(crate) fn commit(mut self) -> Result<()> {
        let mut pipe = self
            .child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("No update pipe"))?;
        pipe.write_all(b"COMMIT\n")?;
        // The worker waits for EOF. Transfer ownership before letting it swap.
        let _ = self.stage.take().unwrap().keep();
        drop(pipe);
        Ok(())
    }
}

pub(crate) fn prepare(entry: &Entry, job: &Job) -> Result<Prepared> {
    let (app, old) = installed()?;
    ensure!(entry.release.version > old.version);
    let token = uuid::Uuid::new_v4().simple().to_string();
    let stage = private_dir()
        .prefix(&format!(".resona-upgrade-{token}"))
        .rand_bytes(0)
        .tempdir_in(app.path().parent().unwrap())?;
    transfer::verify(entry, job).map_err(|_| anyhow::anyhow!("Invalid cached disk image"))?;
    stage_dmg(entry, &old, stage.path(), job, VERSION)?;
    let pair = app.transaction(&token)?;
    upgrade(&pair.staged(), &old, &entry.release.version, VERSION)?;
    ensure!(identity(app.path())? == old);
    pair.validate()?;
    job.check().map_err(|_| anyhow::anyhow!("Cancelled"))?;
    let child = Command::new(env::current_exe()?)
        .arg(SWITCH)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut prepared = Prepared {
        child,
        stage: Some(stage),
    };
    let child = &mut prepared.child;
    writeln!(
        child.stdin.as_mut().unwrap(),
        "{token} {}",
        entry.release.version
    )?;
    let mut pipe = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut bytes = [0; 6];
        let _ = tx.send(pipe.read_exact(&mut bytes).is_ok() && &bytes == b"READY\n");
    });
    ensure!(rx.recv_timeout(LIMIT)?);
    Ok(prepared)
}

pub(crate) fn worker() -> Option<Result<()>> {
    env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new(SWITCH)])
        .then(handoff)
}

fn handoff() -> Result<()> {
    let app = Installation::current(PRODUCT)?;
    let parent = app.verify_parent()?;
    let mut pipe = io::stdin().lock().take(128);
    let mut first = String::new();
    pipe.read_line(&mut first)?;
    let (token, version) = request(&first, cfg!(feature = "test-channel"))
        .ok_or_else(|| anyhow::anyhow!("Invalid request"))?;
    let mut pair = app.transaction(token)?;
    let old = identity(app.path())?;
    let next = upgrade(&pair.staged(), &old, &version, VERSION)?;
    pair.validate()?;
    ensure!(!parent.exited());
    let mut ready = io::stdout().lock();
    ready.write_all(b"READY\n")?;
    ready.flush()?;
    drop(ready);
    let mut commit = String::new();
    pipe.read_to_string(&mut commit)?;
    ensure!(commit == "COMMIT\n");
    let start = Instant::now();
    while !parent.exited() {
        ensure!(start.elapsed() < Duration::from_secs(45));
        thread::sleep(Duration::from_millis(50));
    }
    // The parent is gone. Check both sealed bundles again before the only
    // change to the installation. Keep the backup on any uncertain outcome.
    ensure!(identity(app.path())? == old);
    if !upgrade(&pair.staged(), &old, &version, VERSION).is_ok_and(|candidate| candidate == next) {
        reopen_original(app.path())?;
        bail!("Staged application changed during shutdown");
    }
    let receipt = pair.staged().with_file_name("started");
    let mut confirmed = false;
    let reopen = |updated: bool| -> Result<()> {
        let expected = if updated { &next } else { &old };
        ensure!(&identity(app.path())? == expected);
        if !updated {
            return reopen_original(app.path());
        }
        confirmed = launch_update(app.path(), token, &receipt, &version)?;
        Ok(())
    };
    replace_and_reopen(|| pair.swap().map_err(Into::into), reopen)?;
    if confirmed && identity(app.path())? == next && identity(&pair.staged())? == old {
        pair.discard_backup()?;
    }
    Ok(())
}

fn reopen_original(app: &Path) -> Result<()> {
    let mut launch = Command::new("/usr/bin/open");
    launch.arg("-n");
    launch.args(["--env", &format!("{MANUAL}=1")]);
    run(launch.arg(app))?;
    Ok(())
}

// Ask Launch Services only whether it accepted the launch. Waiting for the
// lifetime of the first process (-W) incorrectly rolled back a successful
// import when Resona relaunched itself under a new PID.
fn launch_update(app: &Path, token: &str, receipt: &Path, version: &Version) -> Result<bool> {
    let launch = Command::new("/usr/bin/open")
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin:/bin:/sbin")
        .args(["-n", "--env", &format!("{RECEIPT}={token}")])
        .arg(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    wait_for_launch(launch, receipt, version, LIMIT)
}

fn wait_for_launch(
    launch: Child,
    receipt: &Path,
    version: &Version,
    limit: Duration,
) -> Result<bool> {
    let mut launch = Some(launch);
    let start = Instant::now();
    loop {
        let ready = receipt
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 64)
            && fs::read_to_string(receipt).is_ok_and(|s| s == version.to_string());
        if ready || start.elapsed() >= limit {
            if let Some(mut pending) = launch {
                // This child is the launcher, never the application.
                let _ = pending.kill();
                let _ = pending.wait();
            }
            // An unremovable receipt is a cleanup problem, never a reason to
            // roll back over the live replacement.
            return Ok(ready && fs::remove_file(receipt).is_ok());
        }
        if let Some(pending) = launch.as_mut() {
            match pending.try_wait() {
                Ok(Some(status)) if status.success() => launch = None,
                Ok(Some(status)) if status.code().is_some() => {
                    bail!("Launch Services refused the update")
                }
                Ok(Some(_)) | Err(_) => return Ok(false),
                Ok(None) => (),
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
#[test]
fn accepted_launch_waits_for_receipt_and_never_undoes_a_relaunch() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("started");
    let version = Version::new(0, 3, 3);
    let accepted = || Command::new("/usr/bin/true").spawn();
    let timeout = Duration::from_millis(350);
    assert!(!wait_for_launch(accepted()?, &path, &version, timeout)?);
    let file = path.clone();
    let writer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(170));
        fs::write(file, "0.3.3")
    });
    assert!(wait_for_launch(
        accepted()?,
        &path,
        &version,
        Duration::from_secs(3)
    )?);
    writer.join().unwrap()?;
    assert!(!path.exists());
    let rejected = Command::new("/usr/bin/false").spawn()?;
    assert!(wait_for_launch(rejected, &path, &version, timeout).is_err());
    Ok(())
}

// Only a randomly named, private sibling containing the previous bundle can
// receive this acknowledgement. No path is taken from the environment.
pub(crate) fn confirm_launch(win: &mut gpui::Window) {
    let Ok(token) = env::var(RECEIPT) else { return };
    // GPUI has rendered the initial window by the first frame callback.
    // An idle welcome screen may not produce a second display-link tick.
    // Defer within this window so closing it cancels the acknowledgement.
    win.on_next_frame(move |win, cx| {
        win.defer(cx, move |_, cx| {
            cx.background_spawn(async move {
                let _ = Installation::acknowledge_launch(
                    PRODUCT,
                    &token,
                    VERSION,
                    |running, installed| {
                        let Ok(live) = identity(running) else {
                            return false;
                        };
                        live.version.to_string() == VERSION
                            && identity(installed).is_ok_and(|target| target == live)
                    },
                );
            })
            .detach();
        });
    });
}

#[cfg(test)]
#[test]
#[ignore = "Supply a previous signed bundle, the current same-channel DMG and its expected SHA-256"]
fn signed_test_image_preserves_quarantine_and_rejects_modified_content() -> Result<()> {
    use crate::updates::release::{Asset, Platform, Release};
    let old_path = std::path::PathBuf::from(env::var_os("RESONA_TEST_OLD_APP").expect("old app"))
        .canonicalize()?;
    let image = std::path::PathBuf::from(env::var_os("RESONA_TEST_NEW_IMAGE").expect("DMG"))
        .canonicalize()?;
    let old = identity(&old_path)?;
    let version = Version::parse(VERSION)?;
    ensure!(old.version < version);
    if let Some(other) = env::var_os("RESONA_TEST_OTHER_CHANNEL_APP") {
        let other = Path::new(&other).canonicalize()?;
        ensure!(identity(&other).is_err());
    }
    let digest = env::var("RESONA_TEST_NEW_SHA256")?;
    ensure!(digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()));
    let platform = Platform::Dmg;
    let entry = Entry {
        release: Release {
            version: version.clone(),
            preview: cfg!(feature = "test-channel"),
            notes: String::new(),
            asset: Some(Asset {
                id: 1,
                name: platform.name(&version),
                size: image.metadata()?.len(),
                digest: format!("sha256:{digest}"),
            }),
        },
        platform,
        directory: image.parent().unwrap().into(),
        checked_at: 0,
        authenticated: false,
        complete: true,
    };
    ensure!(entry.file() == image);
    let job = Job::new(120);
    transfer::verify(&entry, &job).map_err(|_| anyhow::anyhow!("Wrong image"))?;
    let stage = private_dir().tempdir()?;
    let root = stage.path().canonicalize()?;
    let installed = &old.version.to_string();
    stage_dmg(&entry, &old, &root, &job, installed)?;
    let target = root.join(PRODUCT.bundle());
    let next = upgrade(&target, &old, &version, installed)?;
    ensure!(
        run(Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&target))?
        .contains("Resona")
    );
    ensure!(upgrade(&target, &old, &old.version, installed).is_err());
    ensure!(upgrade(&old_path, &next, &old.version, VERSION).is_err());
    fs::write(
        target.join("Contents/Resources/release-notes.md"),
        b"modified",
    )?;
    ensure!(identity(&target).is_err());
    Ok(())
}
