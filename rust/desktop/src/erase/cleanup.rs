//! Disposal is restricted to the active profile and the exact installed macOS
//! bundle. There is no recursive removal of a library or profile directory.
use super::Action;
use crate::{Profile, updates::regular};
use anyhow::{Context, Result, ensure};
use resona_library::Library;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const MARKER: &str = "installation.json";
const PROFILE_FILES: [&str; 4] = [
    MARKER,
    "tasks-view.json",
    "setupGuide.json",
    crate::models::DICTATION_HINT,
];

#[derive(Clone, Debug)]
pub(super) struct Target {
    profile: PathBuf,
    models: PathBuf,
    library: PathBuf,
    bundle: Option<Bundle>,
    #[cfg(all(feature = "installed", not(feature = "test-channel")))]
    reset_route: Option<crate::profile::ResetRoute>,
}

#[derive(Clone, Debug)]
struct Bundle {
    applications: PathBuf,
    executable: PathBuf,
}

impl Bundle {
    fn check(&self, profile: &Path, library: &Path) -> Result<PathBuf> {
        let bundle = self.applications.join("Resona.app");
        let binary = bundle.join("Contents/MacOS/Resona");
        ensure!(
            self.executable == binary
                && regular(&bundle)?.is_some_and(|m| m.is_dir())
                && regular(&binary)?.is_some_and(|m| m.is_file())
                && binary.canonicalize()?
                    == self
                        .applications
                        .canonicalize()?
                        .join("Resona.app/Contents/MacOS/Resona"),
            "Resona must be installed in /Applications"
        );
        let real = bundle.canonicalize()?;
        for path in [profile, library] {
            ensure!(
                !path.starts_with(&bundle) && !path.canonicalize()?.starts_with(&real),
                "The library must be outside the application bundle"
            );
        }
        Ok(bundle)
    }
}

fn directory(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute() && path.parent().is_some() && regular(path)?.is_some_and(|m| m.is_dir()),
        "Invalid directory"
    );
    Ok(path.canonicalize()?)
}

fn check_file(path: &Path) -> Result<bool> {
    let Some(meta) = regular(path)? else {
        return Ok(false);
    };
    ensure!(
        meta.is_file() && !meta.permissions().readonly(),
        "Invalid profile file"
    );
    Ok(true)
}

impl Target {
    pub(super) fn new(profile: &Profile, action: Action) -> Result<Self> {
        ensure!(
            super::primary(profile) && (!cfg!(test) || profile.explicit_profile),
            "Invalid profile"
        );
        #[cfg(feature = "test-channel")]
        ensure!(
            regular(&profile.path().join("preview-library"))?.is_none(),
            "Cannot clean the original library from Test"
        );
        let bundle = if action == Action::Application {
            ensure!(
                Self::can_uninstall(profile),
                "Resona must be installed in /Applications"
            );
            Some(Bundle {
                applications: "/Applications".into(),
                executable: std::env::current_exe()?,
            })
        } else {
            None
        };
        let target = Self {
            profile: profile.path().to_owned(),
            models: profile.models(),
            library: profile.library.root().to_owned(),
            bundle,
            #[cfg(all(feature = "installed", not(feature = "test-channel")))]
            reset_route: if action == Action::All {
                crate::profile::ResetRoute::for_profile(profile)?
            } else {
                None
            },
        };
        target.verify_models()?;
        if let Some(app) = &target.bundle {
            app.check(&target.profile, &target.library)?;
            check_file(&target.profile.join(MARKER))?;
        }
        if action == Action::All {
            for name in PROFILE_FILES {
                check_file(&target.profile.join(name))?;
            }
            ensure!(
                resona_library::library_location(&target.profile, None)?.canonicalize()?
                    == target.library.canonicalize()?,
                "Library changed"
            );
        }
        Ok(target)
    }
    pub(super) fn can_uninstall(profile: &Profile) -> bool {
        cfg!(all(
            target_os = "macos",
            feature = "installed",
            not(feature = "test-channel"),
            not(test)
        )) && !profile.explicit_profile
            && std::env::current_exe()
                .is_ok_and(|exe| exe == Path::new("/Applications/Resona.app/Contents/MacOS/Resona"))
    }
    fn verify_models(&self) -> Result<bool> {
        let profile = directory(&self.profile)?;
        let library = directory(&self.library)?;
        let expected = profile.join("models");
        ensure!(
            self.models == self.profile.join("models")
                && !library.starts_with(&expected)
                && !expected.starts_with(&library),
            "Invalid model directory"
        );
        let Some(meta) = regular(&self.models)? else {
            return Ok(false);
        };
        ensure!(
            meta.is_dir() && self.models.canonicalize()? == expected,
            "Invalid model directory"
        );
        Ok(true)
    }
    pub(super) fn recycle(&self, mut trash: impl FnMut(&Path) -> io::Result<()>) -> Result<()> {
        if let Some(app) = &self.bundle {
            app.check(&self.profile, &self.library)?;
        }
        if self.verify_models()? {
            trash(&self.models)?;
        }
        if let Some(app) = &self.bundle {
            let path = app.check(&self.profile, &self.library)?;
            trash(&path)?;
            let marker = self.profile.join(MARKER);
            if check_file(&marker)? {
                fs::remove_file(marker)?;
            }
        }
        Ok(())
    }

    /// The vault changes its pointer only after it has staged its managed files.
    /// Keep a sibling directory for rollback until that operation commits.
    pub(super) fn erase(&self, writer: &mut Library) -> Result<()> {
        ensure!(
            writer.is_writable()
                && !writer.is_preview()
                && writer.root() == self.library
                && self.bundle.is_none(),
            "Library changed"
        );
        let models = self.verify_models()?;
        // Stage before touching data. Only a completed erase may change
        // routing. A failure or crash must retain the old pointer checks.
        #[cfg(all(feature = "installed", not(feature = "test-channel")))]
        let reset = self
            .reset_route
            .as_ref()
            .map(|route| route.stage())
            .transpose()?;
        let root = directory(&self.profile)?;
        let stage = tempfile::Builder::new()
            .prefix(".resona-reset-")
            .tempdir_in(&self.profile)?
            .keep();
        let verify = || -> Result<()> {
            ensure!(
                directory(&self.profile)? == root
                    && directory(&stage)?.parent() == Some(root.as_path()),
                "Profile changed"
            );
            Ok(())
        };
        let mut moved = Vec::new();
        let mut transfer = || -> Result<()> {
            for name in PROFILE_FILES.into_iter().chain(models.then_some("models")) {
                verify()?;
                let src = self.profile.join(name);
                if name == "models" {
                    ensure!(self.verify_models()?, "Model directory changed");
                } else if !check_file(&src)? {
                    continue;
                }
                let dest = stage.join(name);
                ensure!(regular(&dest)?.is_none(), "Profile changed");
                fs::rename(src, &dest)?;
                moved.push(name);
            }
            writer
                .erase(&self.profile)
                .context("Could not erase library")?;
            Ok(())
        };
        if let Err(err) = transfer() {
            if writer.is_writable() {
                for name in moved.into_iter().rev() {
                    verify()?;
                    let from = stage.join(name);
                    let dest = self.profile.join(name);
                    ensure!(
                        regular(&dest)?.is_none() && regular(&from)?.is_some(),
                        "Profile changed during rollback"
                    );
                    fs::rename(from, dest)?;
                }
                fs::remove_dir(stage)?;
            }
            return Err(err);
        }
        for name in moved {
            verify()?;
            let path = stage.join(name);
            if name == "models" {
                ensure!(
                    directory(&path)? == directory(&stage)?.join("models"),
                    "Model directory changed"
                );
                fs::remove_dir_all(path)?;
            } else if check_file(&path)? {
                fs::remove_file(path)?;
            }
        }
        fs::remove_dir(stage)?;
        #[cfg(all(feature = "installed", not(feature = "test-channel")))]
        if let (Some(route), Some(file)) = (&self.reset_route, reset) {
            route.commit(file)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
