//! Finder can launch an .app with "/" as its working directory. Installed
//! builds keep the original Electron profile available for copy import. Local builds keep separate profiles.
use crate::updates::regular;
use anyhow::{Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn profile_override(
    selected: Option<PathBuf>,
    from_env: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<PathBuf>> {
    let path = selected.or_else(from_env);
    ensure!(
        path.as_ref()
            .is_none_or(|path| !path.as_os_str().is_empty()),
        "Expected an isolated profile directory"
    );
    Ok(path)
}

/// The public Electron channel uses appData/Resona, even when the Rust
/// destination is in its GPUI sandbox. Computing this path must not create it.
pub(super) fn electron_profile(
    explicit: bool,
    mac: bool,
    base: impl FnOnce(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if explicit {
        return None;
    }
    let mut path = base(if mac { "HOME" } else { "APPDATA" })
        .filter(|path| path.is_absolute() && path.parent().is_some())?;
    if mac {
        path.push("Library/Application Support");
    }
    Some(path.join("Resona"))
}

fn folder(home: &Path, product: &str, parents: &[&str]) -> Result<PathBuf> {
    ensure!(
        home.is_absolute() && home.parent().is_some() && home.is_dir(),
        "Missing home directory"
    );
    ensure!(
        matches!(product, "Resona" | "Resona Test"),
        "Unknown channel"
    );
    let mut path = home.to_owned();
    for dir in parents.iter().copied().chain([product]) {
        path.push(dir);
        match regular(&path)? {
            None => {
                let builder = &mut fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(&path)?;
            }
            Some(m) => ensure!(m.is_dir(), "Unexpected profile path"),
        }
    }
    Ok(path)
}

pub(super) fn resolve(
    explicit: Option<PathBuf>,
    base: impl FnOnce(&str) -> Option<PathBuf>,
    product: &str,
    mac: bool,
    installed: bool,
) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path);
    }
    let (variable, parents) = resona_cli::default_profile_root(mac, installed);
    let Some(variable) = variable else {
        return Ok(parents.iter().collect::<PathBuf>().join(product));
    };
    folder(
        &base(variable).ok_or_else(|| anyhow::anyhow!("Missing {variable}"))?,
        product,
        parents,
    )
}

pub(super) fn vault(
    profile: &Path,
    installed: bool,
    explicit: bool,
    test_channel: bool,
    documents: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf> {
    let standard = installed && !explicit && !test_channel;
    let documents = if standard { documents() } else { None };
    let root = resona_library::library_location(profile, documents.as_deref())?;
    // A missing Windows known folder must not silently create an AppData
    // library. Existing pointers and nonempty legacy vaults remain usable.
    if standard && cfg!(windows) && documents.is_none() && root == profile.join("vault") {
        ensure!(
            root.is_dir() && fs::read_dir(&root)?.next().transpose()?.is_some(),
            "Windows Documents folder is unavailable"
        );
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_electron_profile_uses_platform_app_data_and_skips_isolated_launches() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("synthetic-app-data");
        assert_eq!(
            electron_profile(false, true, |name| {
                assert_eq!(name, "HOME");
                Some(base.clone())
            }),
            Some(base.join("Library/Application Support/Resona"))
        );
        assert_eq!(
            electron_profile(false, false, |name| {
                assert_eq!(name, "APPDATA");
                Some(base.clone())
            }),
            Some(base.join("Resona"))
        );

        let from_args = profile_override(Some(base.join("from-args")), || {
            panic!("The CLI override takes precedence over RESONA_PROFILE")
        })
        .unwrap();
        let from_env = profile_override(None, || Some(base.join("from-env"))).unwrap();
        for selected in [from_args, from_env] {
            assert!(selected.is_some());
            assert_eq!(
                electron_profile(selected.is_some(), true, |_| {
                    panic!("An isolated launch must not consult platform app data")
                }),
                None
            );
        }
        assert!(profile_override(None, || Some(PathBuf::new())).is_err());
        assert!(electron_profile(false, true, |_| Some("relative".into())).is_none());
    }

    #[test]
    fn fresh_stable_uses_documents_unless_a_location_was_stored() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let profile = tmp.path().join("Resona");
        let docs = tmp.path().join("Documents");
        fs::create_dir(&profile)?;
        fs::create_dir_all(&docs)?;
        #[cfg(windows)]
        assert!(vault(&profile, true, false, false, || None).is_err());
        assert_eq!(
            vault(&profile, true, false, false, || Some(docs.clone()))?,
            docs.join("Resona")
        );
        fs::create_dir_all(docs.join("Resona"))?;
        fs::write(docs.join("Resona/personal"), "unmanaged")?;
        for (installed, explicit, test_channel) in [
            (true, true, false),
            (true, false, true),
            (false, false, false),
        ] {
            assert_eq!(
                vault(&profile, installed, explicit, test_channel, || panic!(
                    "unexpected Documents lookup"
                ))?,
                profile.join("vault")
            );
        }
        let destination = vault(&profile, true, false, false, || Some(docs.clone()))?;
        assert_eq!(destination, docs.join("Resona (2)"));
        let moved = tmp.path().join("manual");
        resona_library::Library::open_writable(&moved)?.remember_location(&profile)?;
        assert_eq!(
            vault(&profile, true, false, false, || Some(docs.clone()))?,
            moved
        );
        assert_eq!(
            fs::read_to_string(docs.join("Resona/personal"))?,
            "unmanaged"
        );
        Ok(())
    }

    #[test]
    fn finder_default_is_channel_local_and_explicit_profiles_never_touch_home() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let home = tmp.path().join("home");
        fs::create_dir(&home)?;
        let base = home.join("Library/Application Support");
        let custom = tmp.path().join("explicit");
        let explicit = resolve(
            Some(custom.clone()),
            |_| panic!("explicit launch inspected HOME"),
            "Resona",
            true,
            false,
        )?;
        assert_eq!(explicit, custom);
        assert!(!base.exists());
        assert!(resolve(None, |_| None, "Resona", true, false).is_err());
        let release = resolve(None, |_| Some(home.clone()), "Resona", true, false)?;
        assert_eq!(release, base.join("Resona GPUI Sandbox/Resona"));
        assert!(!base.join("Resona GPUI Sandbox/Resona Test").exists());
        let test = resolve(None, |_| Some(home.clone()), "Resona Test", true, false)?;
        assert_eq!(test, base.join("Resona GPUI Sandbox/Resona Test"));
        assert!(!base.join("Resona").exists() && !base.join("Resona Test").exists());
        let mut stable = resona_library::Library::open_writable(release.join("vault"))?;
        stable.remember_location(&release)?;
        stable.update_settings(serde_json::json!({"theme":"dark","listen":false}))?;
        let mut beta = resona_library::Library::open_writable(test.join("vault"))?;
        beta.remember_location(&test)?;
        beta.update_settings(serde_json::json!({"theme":"light","listen":false}))?;
        assert_eq!(
            resona_library::library_location(&release, None)?,
            release.join("vault")
        );
        assert_eq!(
            resona_library::library_location(&test, None)?,
            test.join("vault")
        );
        assert_eq!(
            resona_library::Library::open(test.join("vault"))?.settings()["theme"],
            "light"
        );
        assert_eq!(
            resona_library::Library::open(release.join("vault"))?.settings()["theme"],
            "dark"
        );
        #[cfg(feature = "test-channel")]
        {
            assert_eq!(super::super::adjacent_profile(&test)?, release);
            resona_library::select_preview(&test, &release, true)?;
            assert_eq!(
                resona_library::selected_preview(&test, &release)?.unwrap(),
                release.join("vault")
            );
        }
        Ok(())
    }

    #[test]
    fn installed_profiles_preserve_the_electron_import_source() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for mac in [true, false] {
            for name in ["Resona", "Resona Test"] {
                let base = tmp.path().join(if mac { "home" } else { "roaming" });
                fs::create_dir_all(&base)?;
                let expected = if mac {
                    base.join("Library/Application Support")
                } else {
                    base.clone()
                }
                .join("Resona GPUI")
                .join(name);
                let electron = electron_profile(false, mac, |_| Some(base.clone())).unwrap();
                assert_ne!(expected, electron);
                assert!(!electron.exists());
                let explicit = tmp.path().join("manual");
                assert_eq!(
                    resolve(
                        Some(explicit.clone()),
                        |_| panic!("unexpected profile lookup"),
                        name,
                        mac,
                        true
                    )?,
                    explicit
                );
                assert!(!expected.exists());
                assert!(resolve(None, |_| None, name, mac, true).is_err());
                assert!(
                    resolve(None, |_| Some(PathBuf::from("relative")), name, mac, true).is_err()
                );
                assert_eq!(
                    resolve(
                        None,
                        |variable| {
                            assert_eq!(variable, if mac { "HOME" } else { "APPDATA" });
                            Some(base.clone())
                        },
                        name,
                        mac,
                        true
                    )?,
                    expected
                );
                fs::write(expected.join("sentinel"), name)?;
                let dev = resolve(None, |_| Some(base.clone()), name, mac, false)?;
                assert_ne!(dev, expected);
                assert!(!dev.join("sentinel").exists());
                if !mac {
                    assert_eq!(dev, base.join("Resona GPUI Sandbox").join(name));
                }
            }
        }
        Ok(())
    }
}
