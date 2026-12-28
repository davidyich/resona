//! Per-user Windows Stable only. The internal native key stays constant so
//! existing 0.3.x updaters and custom /D paths continue to work.
use super::{Platform, payload, regular};
use crate::profile::{PRODUCT, VERSION};
use anyhow::{Context, Result, ensure};
use resona_platform::shell_link::{Shell, retire};
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows_registry::{CURRENT_USER, Key, Transaction, Type};

const NATIVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Resona GPUI";
// electron-builder UUID.v5("run.devos.resona", 50e065bc-3134-11e6-9bab-38c9862bdaf3).
const INSTALL: &str = r"Software\4244f212-5272-54b7-b035-61dd4390e23a";
const UNINSTALL: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\4244f212-5272-54b7-b035-61dd4390e23a";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
use payload::{LINK, OLD, same};

fn text(key: &Key, name: &str) -> Result<String> {
    ensure!(key.get_type(name)? == Type::String);
    let value = key.get_string(name)?;
    ensure!(!value.contains('\0'));
    Ok(value)
}

pub(crate) fn registered() -> Result<bool> {
    let exe = std::env::current_exe()?;
    let Some(dir) = Platform::installation(&exe) else {
        return Ok(false);
    };
    let marker = dir.join(".resona-installed");
    if regular(&marker)?.is_none() {
        return Ok(false);
    }
    ensure!(fs::read(marker)? == VERSION.as_bytes());
    let key = CURRENT_USER.open(NATIVE)?;
    ensure!(
        same(Path::new(&text(&key, "InstallLocation")?), dir)
            && text(&key, "DisplayName")? == PRODUCT
            && text(&key, "DisplayVersion")? == VERSION
            && text(&key, "UninstallString")?
                .eq_ignore_ascii_case(&format!(r#""{}\Uninstall.exe""#, dir.display()))
            && fs::read(dir.join(".gpui-Stable"))? == VERSION.as_bytes(),
        "Resona installation changed. Run setup again."
    );
    Ok(true)
}

fn links(shell: &Shell) -> Result<[PathBuf; 2]> {
    Ok([
        shell.programs()?,
        dirs::desktop_dir().context("Missing desktop")?,
    ])
}

impl payload::Shortcuts for Shell {
    fn target(&self, file: &Path) -> Result<Option<PathBuf>> {
        Ok(self.target(file)?)
    }
    fn save(&self, file: &Path, exe: &Path) -> Result<()> {
        Ok(self.save(file, exe, crate::profile::APP_ID)?)
    }
}

/// Only the fixed flags from the installer are accepted. No arbitrary paths.
pub(crate) fn installer_action() -> Option<Result<()>> {
    let remove = match std::env::args().nth(1)?.as_str() {
        "--setup-links" => false,
        "--remove-links" => true,
        _ => return None,
    };
    Some((|| {
        ensure!(std::env::args_os().count() == 2 && registered()?);
        let exe = std::env::current_exe()?;
        let shell = Shell::new()?;
        if !remove {
            if legacy_present()? {
                return replace_electron(&shell, &exe);
            }
            return payload::repair(&shell, links(&shell)?, &exe, None);
        }
        for dir in links(&shell)? {
            for file in [dir.join(LINK), dir.join(OLD)] {
                if payload::points_to(&shell, &file, &exe)? {
                    fs::remove_file(file)?;
                }
            }
        }
        resona_platform::startup::Channel::Stable.change(false)?;
        Ok(())
    })())
}

fn legacy_present() -> Result<bool> {
    match CURRENT_USER.open(INSTALL) {
        Ok(key) => Ok(key.values()?.next().is_some()),
        Err(err) if err.code().0 as u32 == 0x80070002 => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn remove_fields(key: &Key, fields: &[&str]) -> Result<()> {
    let names = key.values()?.map(|(name, _)| name).collect::<Vec<_>>();
    ensure!(key.keys()?.next().is_none() && names.iter().all(|n| fields.contains(&n.as_str())));
    for name in names {
        key.remove_value(name)?;
    }
    Ok(())
}

// Setup owns program replacement. A previous import and its source can have
// diverged. Never open, reconcile or delete either library to replace binaries.
fn replace_electron(shell: &Shell, exe: &Path) -> Result<()> {
    let destination = exe.parent().context("Missing installation folder")?;
    let electron = crate::profile::electron_import_profile(false).context("Missing AppData")?;
    let native = electron.with_file_name("Resona GPUI").join(PRODUCT);
    ensure!(
        !resona_dictation::regular_instance(&electron),
        "Close the previous Resona"
    );
    let tx = Transaction::new()?;
    let open = |path| {
        CURRENT_USER
            .options()
            .transaction(&tx)
            .read()
            .write()
            .open(path)
    };
    let install = open(INSTALL)?;
    let uninstall = open(UNINSTALL)?;
    let path = text(&install, "InstallLocation")?;
    let root = Path::new(&path);
    ensure!(root.is_absolute() && root.parent().is_some() && !path.starts_with(r"\\"));
    let previous = root.join("Resona.exe");
    let (version, pins) = payload::verify_records(
        &path,
        |name| text(&install, name),
        |name| text(&uninstall, name),
    )?;
    let canonical = root.canonicalize()?.to_string_lossy().to_lowercase();
    let canonical = Path::new(&canonical);
    let disjoint = |protected: &Path| -> Result<()> {
        let other = match protected.canonicalize() {
            Ok(other) => other,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let other = other.to_string_lossy().to_lowercase();
        let other = Path::new(&other);
        ensure!(!canonical.starts_with(other) && !other.starts_with(canonical));
        Ok(())
    };
    disjoint(destination)?;
    for profile in [&native, &electron] {
        disjoint(profile)?;
        let pointer = profile.join("library-location.json");
        if let Some(meta) = regular(&pointer)? {
            ensure!(meta.is_file() && meta.len() <= 65536);
            let location: serde_json::Value = serde_json::from_slice(&fs::read(pointer)?)?;
            let saved = Path::new(
                location["path"]
                    .as_str()
                    .context("Missing library location")?,
            );
            ensure!(saved.is_absolute());
            disjoint(saved)?;
        }
    }
    let name = if version == "0.2.5" {
        "retiring-electron-025".to_owned()
    } else {
        format!("retiring-electron-{version}")
    };
    // Resume an interrupted 0.3.3 retirement as well. New receipts belong
    // to the installation so setup never has to create a user profile.
    let mut receipt = destination.join(&name);
    for profile in [&native, &electron] {
        let prior = profile.join(&name);
        if regular(&prior)?.is_some() {
            ensure!(regular(&receipt)?.is_none());
            receipt = prior;
        }
    }
    let retry = regular(&receipt)?.is_some();
    if retry {
        ensure!(fs::read(&receipt)? == path.as_bytes());
    }
    let plan = payload::verified(root, &pins, retry)?;
    remove_fields(
        &install,
        &["InstallLocation", "KeepShortcuts", "ShortcutName"],
    )?;
    remove_fields(
        &uninstall,
        &[
            "DisplayName",
            "DisplayVersion",
            "DisplayIcon",
            "UninstallString",
            "QuietUninstallString",
            "Publisher",
            "Comments",
            "HelpLink",
            "URLInfoAbout",
            "URLUpdateInfo",
            "Readme",
            "NoModify",
            "NoRepair",
            "EstimatedSize",
        ],
    )?;
    let run = match open(RUN) {
        Ok(key) => Some(key),
        Err(e) if e.code().0 as u32 == 0x80070002 => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(run) = run
        && let Ok(value) = text(&run, PRODUCT)
        && [
            format!(r#""{}""#, previous.display()),
            previous.display().to_string(),
        ]
        .iter()
        .any(|v| v.eq_ignore_ascii_case(&value))
    {
        run.set_string(PRODUCT, format!(r#""{}""#, exe.display()))?;
    }
    drop((install, uninstall));
    for key in [INSTALL, UNINSTALL] {
        resona_platform::shell_link::remove_empty_key(&tx, key)?;
    }
    payload::repair(shell, links(shell)?, exe, Some(&previous))?;
    if !retry {
        use std::io::Write;
        let mut flag = tempfile::NamedTempFile::new_in(destination)?;
        flag.write_all(path.as_bytes())?;
        flag.as_file().sync_all()?;
        flag.persist_noclobber(&receipt)?;
    }
    for file in &plan.files {
        retire(file)?;
    }
    drop(plan.files);
    tx.commit()?;
    // Non-recursive. Any extra files, including user data, stay in place.
    for dir in plan.folders.into_iter().rev().chain([root.to_owned()]) {
        let _ = fs::remove_dir(dir);
    }
    if fs::read(&receipt)? == path.as_bytes() {
        fs::remove_file(receipt)?;
    }
    Ok(())
}
