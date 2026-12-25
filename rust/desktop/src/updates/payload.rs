//! Only files from a matching per-user NSIS inventory may be retired.
//! SHA256(Resona-Setup-0.2.5-win-x64.exe) =
//! 10a1ccb3a6bd9bdfd10454b590536a92f3b289df6da7f7339dd3ffbb1fbf83de.
//! The inner app-64.7z matches all 295 files in the portable ZIP. Include
//! the installer's own Uninstall Resona.exe separately, never execute it.
use super::regular;
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
};

const MANIFEST: &str = include_str!("../../../tools/electron-0.2.5.sha256.txt");

// Each line groups releases with identical bytes at the same path.
// Never mix inventories, even when two releases have the same executable.
fn inventory(version: &str) -> Result<String> {
    if version == "0.2.5" {
        return Ok(MANIFEST.to_owned());
    }
    let patch = version
        .strip_prefix("0.1.")
        .ok_or_else(|| anyhow::anyhow!("Unknown release"))?;
    let mut pins = String::new();
    for line in include_str!("../../../tools/electron-0.1.sha256.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let (patches, file) = line
            .split_once(' ')
            .ok_or_else(|| anyhow::anyhow!("Invalid inventory"))?;
        if patches.split(',').any(|p| p == patch) {
            pins.push_str(file);
            pins.push('\n');
        }
    }
    ensure!(!pins.is_empty(), "Unknown release");
    Ok(pins)
}

pub(super) struct Payload {
    pub files: Vec<File>,
    pub folders: BTreeSet<PathBuf>,
}

pub(super) fn verified(root: &Path, manifest: &str, retry: bool) -> Result<Payload> {
    ensure!(
        root.is_absolute()
            && root.parent().is_some()
            && root.components().all(|c| !matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            ))
    );
    for dir in root.ancestors() {
        ensure!(regular(dir)?.is_some_and(|m| m.is_dir()));
    }
    let mut files = vec![];
    let mut folders = BTreeSet::new();
    for line in manifest.lines() {
        let (expected, name) = line
            .split_once("  ")
            .ok_or_else(|| anyhow::anyhow!("Invalid inventory"))?;
        ensure!(
            !name.contains([':', '\\']) && name.split('/').all(|c| !matches!(c, "" | "." | ".."))
        );
        let file = root.join(name);
        for dir in file.ancestors().skip(1).take_while(|d| *d != root) {
            if folders.insert(dir.to_owned()) {
                ensure!(regular(dir)?.is_none_or(|m| m.is_dir()));
            }
        }
        let Some(meta) = regular(&file)? else {
            ensure!(retry, "Incomplete installation");
            continue;
        };
        ensure!(meta.is_file());
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // GENERIC_READ | DELETE, no sharing, FILE_FLAG_OPEN_REPARSE_POINT.
            // A running image or locked DLL cancels the entire preflight.
            options
                .access_mode(0x80010000)
                .share_mode(0)
                .custom_flags(0x00200000);
        }
        let mut handle = options.open(file)?;
        let mut digest = Sha256::new();
        std::io::copy(&mut handle, &mut digest)?;
        ensure!(
            hex::encode(digest.finalize()) == expected,
            "Changed program file"
        );
        files.push(handle);
    }
    Ok(Payload { files, folders })
}

pub(super) const OLD: &str = "Resona (GPUI).lnk";
pub(super) const LINK: &str = "Resona.lnk";

pub(super) trait Shortcuts {
    fn target(&self, file: &Path) -> Result<Option<PathBuf>>;
    fn save(&self, file: &Path, exe: &Path) -> Result<()>;
}

pub(super) fn verify_records(
    path: &str,
    install: impl Fn(&str) -> Result<String>,
    uninstall: impl Fn(&str) -> Result<String>,
) -> Result<(String, String)> {
    let version = uninstall("DisplayVersion")?;
    let pins = inventory(&version)?;
    let remove = format!(r#""{path}\Uninstall Resona.exe" /currentuser"#);
    ensure!(
        install("ShortcutName")? == "Resona"
            && install("KeepShortcuts")? == "true"
            && uninstall("DisplayName")? == format!("Resona {version}")
            && uninstall("DisplayIcon")?.eq_ignore_ascii_case(&format!(r"{path}\Resona.exe,0"))
            && uninstall("UninstallString")?.eq_ignore_ascii_case(&remove)
            && uninstall("QuietUninstallString")?.eq_ignore_ascii_case(&format!("{remove} /S"))
    );
    Ok((version, pins))
}

pub(super) fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

pub(super) fn points_to(shell: &impl Shortcuts, file: &Path, exe: &Path) -> Result<bool> {
    Ok(regular(file)?.is_some_and(|m| m.is_file())
        && shell.target(file)?.is_some_and(|target| same(&target, exe)))
}

fn put(shell: &impl Shortcuts, path: &Path, exe: &Path, previous: Option<&Path>) -> Result<()> {
    if points_to(shell, path, exe)? {
        return Ok(());
    }
    let temp = tempfile::Builder::new()
        .suffix(".lnk")
        .tempfile_in(path.parent().unwrap())?
        .into_temp_path();
    shell.save(&temp, exe)?;
    ensure!(points_to(shell, &temp, exe)?);
    if let Some(old) = previous {
        ensure!(points_to(shell, path, old)?);
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    ensure!(points_to(shell, path, exe)?);
    Ok(())
}

pub(super) fn repair(
    shell: &impl Shortcuts,
    folders: [PathBuf; 2],
    exe: &Path,
    electron: Option<&Path>,
) -> Result<()> {
    for (index, dir) in folders.iter().enumerate() {
        let link = dir.join(LINK);
        let old = dir.join(OLD);
        let rename = points_to(shell, &old, exe)?;
        if let Some(legacy) = electron
            && points_to(shell, &link, legacy)?
        {
            put(shell, &link, exe, Some(legacy))?;
        } else if (index == 0 || rename) && regular(&link)?.is_none() {
            put(shell, &link, exe, None)?;
        }
        if rename && points_to(shell, &link, exe)? && points_to(shell, &old, exe)? {
            fs::remove_file(old)?;
        }
        if index == 0 && electron.is_some() {
            ensure!(
                points_to(shell, &link, exe)?,
                "Start shortcut belongs to another application"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_files_are_eligible_and_a_failed_preflight_is_reversible() -> Result<()> {
        assert_eq!(MANIFEST.lines().count(), 296);
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?.join("Resona");
        std::fs::create_dir_all(root.join("resources"))?;
        let exe = root.join("Resona.exe");
        let other = root.join("resources/user.wav");
        std::fs::write(&exe, b"app")?;
        std::fs::write(&other, b"personal")?;
        let pins = format!(
            "{:x}  Resona.exe\n{:x}  resources/app.bin",
            Sha256::digest(b"app"),
            Sha256::digest(b"owned")
        );
        assert!(verified(&root, &pins, false).is_err());
        let path = root.join("resources/app.bin");
        std::fs::write(&path, b"foreign")?;
        assert!(verified(&root, &pins, true).is_err());
        assert_eq!(std::fs::read(&exe)?, b"app");
        std::fs::write(&path, b"owned")?;
        let plan = verified(&root, &pins, false)?;
        assert_eq!(plan.files.len(), 2);
        assert!(plan.folders.contains(&root.join("resources")));
        assert_eq!(std::fs::read(&other)?, b"personal");
        drop(plan);
        #[cfg(unix)]
        {
            std::fs::rename(root.join("resources"), root.join("elsewhere"))?;
            std::os::unix::fs::symlink(root.join("elsewhere"), root.join("resources"))?;
            assert!(verified(&root, &pins, false).is_err());
        }
        Ok(())
    }

    struct Fixture;
    impl Shortcuts for Fixture {
        fn target(&self, file: &Path) -> Result<Option<PathBuf>> {
            Ok(Some(fs::read_to_string(file)?.into()))
        }
        fn save(&self, file: &Path, exe: &Path) -> Result<()> {
            Ok(fs::write(file, exe.to_str().unwrap())?)
        }
    }

    #[test]
    fn electron_and_duplicate_links_converge_only_after_success() -> Result<()> {
        for duplicate in [false, true] {
            let tmp = tempfile::tempdir()?;
            let dirs = [tmp.path().join("Start"), tmp.path().join("Desktop")];
            let exe = Path::new(r"C:\Custom\resona.exe");
            let prior = Path::new(r"C:\Programs\Resona\Resona.exe");
            for dir in &dirs {
                fs::create_dir(dir)?;
                Fixture.save(&dir.join(LINK), prior)?;
                if duplicate {
                    Fixture.save(&dir.join(OLD), exe)?;
                }
            }
            repair(&Fixture, dirs.clone(), exe, None)?;
            assert!(points_to(&Fixture, &dirs[0].join(LINK), prior)?);
            for _ in 0..2 {
                repair(&Fixture, dirs.clone(), exe, Some(prior))?;
                for dir in &dirs {
                    assert!(points_to(&Fixture, &dir.join(LINK), exe)?);
                    assert_eq!(fs::read_dir(dir)?.count(), 1);
                }
            }
            fs::write(dirs[0].join(LINK), "foreign")?;
            fs::write(dirs[0].join(OLD), "other")?;
            assert!(repair(&Fixture, dirs.clone(), exe, Some(prior)).is_err());
            assert_eq!(fs::read(dirs[0].join(LINK))?, b"foreign");
            assert_eq!(fs::read(dirs[0].join(OLD))?, b"other");
        }
        Ok(())
    }

    #[test]
    fn legacy_inventory_is_complete_and_version_specific() -> Result<()> {
        for line in include_str!("../../../tools/electron-0.1.sha256.txt")
            .lines()
            .filter(|s| s.starts_with("# 0.1."))
        {
            let fields: Vec<_> = line.split_whitespace().collect();
            let pins = inventory(fields[1])?;
            let mut paths = BTreeSet::new();
            for entry in pins.lines() {
                let (digest, name) = entry.split_once("  ").unwrap();
                assert_eq!(hex::decode(digest)?.len(), 32);
                assert!(paths.insert(name));
            }
            assert_eq!(paths.len(), fields[3].parse::<usize>()?);
            for name in [
                "Resona.exe",
                "Uninstall Resona.exe",
                "resources/app/package.json",
            ] {
                assert!(paths.contains(name));
            }
        }
        for unknown in ["0.1.12", "0.1.022", "0.1.1,2", "0.2.4", "0.3.2"] {
            assert!(inventory(unknown).is_err());
        }
        Ok(())
    }

    #[test]
    fn registry_requires_an_exact_per_user_command_and_version() {
        let fields = |name: &str| {
            Ok(match name {
                "ShortcutName" => "Resona",
                "KeepShortcuts" => "true",
                "DisplayName" => "Resona 0.2.5",
                "DisplayVersion" => "0.2.5",
                "DisplayIcon" => r"C:\Old\Resona.exe,0",
                "UninstallString" => r#""C:\Old\Uninstall Resona.exe" /currentuser"#,
                "QuietUninstallString" => r#""C:\Old\Uninstall Resona.exe" /currentuser /S"#,
                _ => panic!(),
            }
            .to_owned())
        };
        assert!(verify_records(r"C:\Old", fields, fields).is_ok());
        assert!(verify_records(r"C:\Another", fields, fields).is_err());
        for suspect in [
            "DisplayVersion",
            "DisplayName",
            "UninstallString",
            "QuietUninstallString",
            "DisplayIcon",
        ] {
            assert!(
                verify_records(r"C:\Old", fields, |key| if key == suspect {
                    Ok("foreign".into())
                } else {
                    fields(key)
                })
                .is_err()
            );
        }
    }
}
