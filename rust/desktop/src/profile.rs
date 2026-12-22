use crate::{setup::Phase, style::Language};
mod ownership;
mod preferences;
mod sandbox;
use anyhow::{Context, Result, bail};
use gpui::{Pixels, Size, WindowAppearance, px, size};
use resona_library::Library;
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

pub const PRODUCT: &str = if cfg!(feature = "test-channel") {
    "Resona Test"
} else {
    "Resona"
};
pub const APP_ID: &str = if cfg!(feature = "test-channel") {
    "run.devos.resona.test.gpui"
} else {
    "run.devos.resona"
};
pub const VERSION: &str = env!("RESONA_VERSION");

pub(crate) fn electron_import_profile(explicit: bool) -> Option<PathBuf> {
    if !cfg!(any(target_os = "macos", windows)) {
        return None;
    }
    sandbox::electron_profile(explicit, cfg!(target_os = "macos"), |name| {
        env::var_os(name).map(PathBuf::from)
    })
}

pub struct Profile {
    pub library: Library,
    pub size: Size<Pixels>,
    pub lang: Language,
    pub phase: Phase,
    pub(crate) explicit_profile: bool,
    fresh: bool,
    path: PathBuf,
    history: Vec<PathBuf>,
    cli: Option<resona_cli::CliServer>,
    cli_revision: Option<u64>,
    _claim: Arc<Claim>,
    #[cfg(feature = "test-channel")]
    writer: Option<OriginalWriter>,
    #[cfg(feature = "test-channel")]
    original_path: Option<PathBuf>,
    #[cfg(feature = "test-channel")]
    pub(crate) local_workspace: (bool, Option<PathBuf>),
    #[cfg(feature = "test-channel")]
    custom: bool,
}

#[cfg(feature = "test-channel")]
fn adjacent_profile(path: &Path) -> Result<PathBuf> {
    anyhow::ensure!(
        PRODUCT == "Resona Test" && VERSION.contains("-beta."),
        "Invalid Test identity"
    );
    let profile = path
        .parent()
        .context("Missing profile parent")?
        .join("Resona");
    anyhow::ensure!(profile != path, "Expected a separate Test profile");
    Ok(profile)
}

// A sandboxed Test lives outside the Electron profile tree. Select the
// public profile first, but honor a previously pinned sandbox library ID.
#[cfg(feature = "test-channel")]
fn original_for(test: &Path, explicit: bool) -> Result<PathBuf> {
    let adjacent = adjacent_profile(test)?;
    let Some(public) =
        electron_import_profile(explicit).filter(|path| path != &adjacent && path != test)
    else {
        return Ok(adjacent);
    };
    if crate::updates::regular(&test.join("preview-library"))?.is_some() {
        if matches!(
            resona_library::selected_preview(test, &adjacent),
            Ok(Some(_))
        ) {
            return Ok(adjacent);
        }
        // selected_preview verifies the marker again before the open.
        return Ok(public);
    }
    if crate::updates::regular(&public)?.is_some()
        && (crate::updates::regular(&public.join("library-location.json"))?.is_some()
            || crate::updates::regular(&public.join("vault"))?.is_some())
    {
        return Ok(public);
    }
    Ok(adjacent)
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn keychain(
    profile: &Path,
) -> resona_library::Result<impl resona_library::Keychain + use<>> {
    #[cfg(windows)]
    {
        resona_library::WindowsKeychain::for_profile(profile)
    }
    #[cfg(target_os = "macos")]
    {
        resona_library::MacKeychain::for_profile(profile, PRODUCT)
    }
}

// A concurrent child launch can duplicate an open descriptor until exec.
// Unlock at the end of our ownership, independently of those duplicates.
struct ProfileLock(File);

impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) fn native_owner(profile: &Path) -> bool {
    // Probing a peer must never create files in its profile.
    File::open(profile.join("native.lock")).is_ok_and(|file| match file.try_lock_shared() {
        Ok(()) => {
            drop(ProfileLock(file));
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(_)) => false,
    })
}

fn writer_lock(profile: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(profile.join("native-writer.lock"))?)
}

#[cfg(feature = "test-channel")]
struct OriginalWriter {
    profile: PathBuf,
    _marker: ownership::Marker,
    _lock: ProfileLock,
}

#[cfg(feature = "test-channel")]
impl OriginalWriter {
    fn other_owner(path: &Path) -> bool {
        native_owner(path) || resona_dictation::regular_instance(path)
    }

    fn claim(profile: &Path) -> Option<Self> {
        if Self::other_owner(profile) {
            return None;
        }
        let lock = writer_lock(profile).ok()?;
        lock.try_lock().ok()?;
        let lock = ProfileLock(lock);
        let claim = Self {
            profile: profile.to_owned(),
            _marker: ownership::Marker::acquire(profile).ok()?,
            _lock: lock,
        };
        if Self::other_owner(profile) {
            None
        } else {
            Some(claim)
        }
    }
}

struct Claim {
    #[cfg(not(feature = "test-channel"))]
    _marker: ownership::Marker,
    #[cfg(any(windows, target_os = "macos"))]
    _electron: ownership::Lease,
    // Fields drop in declaration order. Remove the peer markers before
    // another launch can take the primary lock.
    _writer: ProfileLock,
    _lease: ProfileLock,
}

impl Claim {
    fn acquire(path: &Path) -> Result<Arc<Self>> {
        let lease = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join("native.lock"))?;
        lease.try_lock().context("Profile already in use")?;
        let lease = ProfileLock(lease);
        #[cfg(any(windows, target_os = "macos"))]
        let electron = ownership::Lease::acquire(path)?;
        let writer = writer_lock(path)?;
        // A running Test process yields its write lease once pending work
        // finishes. The primary instance lock above announces this launch.
        writer.lock()?;
        Ok(Arc::new(Self {
            _lease: lease,
            _writer: ProfileLock(writer),
            #[cfg(not(feature = "test-channel"))]
            _marker: ownership::Marker::acquire(path)?,
            #[cfg(any(windows, target_os = "macos"))]
            _electron: electron,
        }))
    }
}

#[cfg(all(test, unix))]
#[test]
fn profile_reopens_while_child_descriptors_are_still_live() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let profile = dir.path();
    assert!(!native_owner(profile));
    assert!(!profile.join("native.lock").exists());
    let claim = Claim::acquire(profile)?;
    let primary = claim._lease.0.try_clone()?;
    let writer = claim._writer.0.try_clone()?;
    let peer = claim.clone();
    drop(claim);
    assert!(native_owner(profile));
    assert!(Claim::acquire(profile).is_err());
    drop(peer);
    assert!(!native_owner(profile));
    let check = writer_lock(profile)?;
    check.try_lock()?;
    check.unlock()?;
    let _next = Claim::acquire(profile)?;
    drop((primary, writer));
    assert!(native_owner(profile));
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FirstFrame {
    Welcome,
    Opening,
    Library,
}

#[derive(Clone)]
pub struct Launch {
    pub bounds: Size<Pixels>,
    path: PathBuf,
    welcome: bool,
    access: bool,
    locale: String,
    explicit_profile: bool,
    claim: Option<Arc<Claim>>,
}

impl Launch {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut selected = None;
        let mut welcome = false;
        let mut access = false;
        let mut locale = sys_locale::get_locale().unwrap_or_default();
        let mut bounds = size(px(1030.), px(748.));
        for arg in args {
            if let Some(value) = arg.strip_prefix("--user-data-dir=") {
                if value.is_empty() {
                    bail!("Expected an isolated profile directory")
                }
                selected = Some(PathBuf::from(value));
            } else if let Some(lang) = arg.strip_prefix("--lang=") {
                locale = lang.to_owned();
            } else if arg == "--onboarding" {
                welcome = true;
            } else if arg == "--setup-access" {
                access = true;
            } else if let Some(value) = arg.strip_prefix("--size=") {
                let (w, h) = value.split_once('x').context("Expected WIDTHxHEIGHT")?;
                bounds = size(
                    px(f32::from(w.parse::<u16>()?.max(560))),
                    px(f32::from(h.parse::<u16>()?.max(410))),
                );
            } else {
                bail!("Unknown option {arg}")
            }
        }
        let selected = sandbox::profile_override(selected, || {
            env::var_os("RESONA_PROFILE").map(PathBuf::from)
        })?;
        let explicit_profile = selected.is_some();
        let path = sandbox::resolve(
            selected,
            |name| env::var_os(name).map(PathBuf::from),
            PRODUCT,
            cfg!(target_os = "macos"),
            cfg!(feature = "installed"),
        )?;
        fs::create_dir_all(&path)?;
        let path = std::path::absolute(path)?;
        Ok(Self {
            claim: None,
            bounds,
            path,
            welcome,
            access,
            locale,
            explicit_profile,
        })
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn selected_original(&self) -> bool {
        adjacent_profile(&self.path).is_ok()
            && crate::updates::regular(&self.path.join("preview-library"))
                .is_ok_and(|v| v.is_some_and(|m| m.is_file()))
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn return_to_test(&mut self) -> Result<()> {
        anyhow::ensure!(
            self.claim.is_some() && self.selected_original(),
            "Expected an active preview"
        );
        Library::leave_original(&self.path, &adjacent_profile(&self.path)?, false)?;
        Ok(())
    }

    // Called off the UI thread, before the user chooses a setup path. Never
    // create a vault, acquire an Electron writer or request Keychain access.
    pub(crate) fn import_available(&self) -> bool {
        let Some(electron) = electron_import_profile(self.explicit_profile) else {
            return false;
        };
        if electron == self.path
            || self
                .path
                .join("installation.json")
                .try_exists()
                .unwrap_or(true)
        {
            return false;
        }
        let Ok(current) = resona_library::library_location(&self.path, None) else {
            return false;
        };
        // Reinstalling over a populated library must not offer to replace it
        // during setup. Import remains available in Settings.
        let current = match fs::read_dir(&current) {
            Ok(mut entries) if current == self.path.join("vault") => {
                if entries
                    .any(|entry| !entry.is_ok_and(|entry| entry.file_name() == ".resona-library"))
                {
                    return false;
                }
                current
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => self.path.clone(),
            _ => return false,
        };
        crate::storage::source::discover(&electron, &self.path, &current)
            .is_ok_and(|found| found.is_some())
    }

    pub fn language(&self) -> Language {
        let marker = fs::read(self.path.join("installation.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        preferences::opening_language(marker.as_ref(), &self.locale)
    }

    // Hold the single-instance lock through setup, but defer the vault,
    // recovery, and system keychain until the user actually opens it.
    pub(crate) fn first_frame(&mut self) -> Result<FirstFrame> {
        if self.claim.is_none() {
            self.claim = Some(Claim::acquire(&self.path)?);
        }
        #[cfg(feature = "test-channel")]
        if self.selected_original() {
            return Ok(FirstFrame::Opening);
        }
        let marker = fs::read(self.path.join("installation.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if !self.access
            && !marker.as_ref().is_some_and(|m| m["pendingAccess"] == true)
            && (self.welcome || marker.is_none())
        {
            return Ok(FirstFrame::Welcome);
        }
        let root = sandbox::vault(
            &self.path,
            cfg!(feature = "installed"),
            self.explicit_profile,
            cfg!(feature = "test-channel"),
            dirs::document_dir,
        )?;
        if !self.access
            && !marker.as_ref().is_some_and(|m| m["pendingAccess"] == true)
            && (!root.try_exists()? || fs::read_dir(&root)?.next().is_none())
        {
            return Ok(FirstFrame::Welcome);
        }
        if Self::protected(&root)? {
            return Ok(FirstFrame::Opening);
        }
        Ok(FirstFrame::Library)
    }

    fn protected(root: &Path) -> Result<bool> {
        Ok(root.join("master.key").try_exists()? || root.join(".resona-recovery").try_exists()?)
    }

    pub(crate) fn opening_protected(&self) -> Result<bool> {
        #[cfg(feature = "test-channel")]
        if self.selected_original() {
            return Self::protected(
                &resona_library::selected_preview(
                    &self.path,
                    &original_for(&self.path, self.explicit_profile)?,
                )?
                .context("Missing selection")?,
            );
        }
        let root = sandbox::vault(
            &self.path,
            cfg!(feature = "installed"),
            self.explicit_profile,
            cfg!(feature = "test-channel"),
            dirs::document_dir,
        )?;
        Self::protected(&root)
    }

    pub(crate) fn previous_library(&self) -> Option<PathBuf> {
        self.claim.as_ref()?;
        #[cfg(feature = "test-channel")]
        if self.selected_original() {
            return None;
        }
        Library::previous_library(&self.path).ok().flatten()
    }

    pub(crate) fn restore_previous_library(&self, selected: &Path) -> Result<()> {
        anyhow::ensure!(
            self.previous_library().as_deref() == Some(selected),
            "Library changed"
        );
        Ok(Library::restore_previous_library(&self.path, selected)?)
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn select_original(&mut self) -> Result<()> {
        anyhow::ensure!(
            self.claim.is_some() && !self.selected_original(),
            "Expected an idle Test launch"
        );
        resona_library::select_preview(
            &self.path,
            &original_for(&self.path, self.explicit_profile)?,
            true,
        )?;
        Ok(())
    }
}

impl Profile {
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.path
    }
    #[cfg(test)]
    pub(crate) fn previous_library(&self) -> Option<&Path> {
        self.history.first().map(PathBuf::as_path)
    }
    pub(crate) fn library_history(&self) -> &[PathBuf] {
        &self.history
    }
    #[cfg(test)]
    pub(crate) fn load_with_args(args: impl IntoIterator<Item = String>) -> Result<Self> {
        Self::open(Launch::parse(args)?, None)
    }

    pub fn open(launch: Launch, password: Option<&str>) -> Result<Self> {
        let Launch {
            claim,
            path,
            bounds,
            welcome,
            mut access,
            locale,
            explicit_profile,
        } = launch;
        let claim = match claim {
            Some(claim) => claim,
            None => Claim::acquire(&path)?,
        };
        let root = sandbox::vault(
            &path,
            cfg!(feature = "installed"),
            explicit_profile,
            cfg!(feature = "test-channel"),
            dirs::document_dir,
        )?;
        let fresh = !root.try_exists()? || fs::read_dir(&root)?.next().is_none();
        #[cfg(not(feature = "test-channel"))]
        let (mut library, using_original) = (crate::storage::open(&root, &path, password)?, false);
        #[cfg(feature = "test-channel")]
        let (mut library, using_original, original_writer, original_path) = {
            let selected = crate::updates::regular(&path.join("preview-library"))?.is_some();
            if selected {
                let adjacent = original_for(&path, explicit_profile)?;
                let original = resona_library::selected_preview(&path, &adjacent)?
                    .context("Missing selection")?;
                anyhow::ensure!(
                    root != original
                        && (!root.try_exists()?
                            || root.canonicalize()? != original.canonicalize()?),
                    "Test and Original must be separate"
                );
                let writer = OriginalWriter::claim(&adjacent);
                let source = Self::open_test_library(&original, &path, password, writer.is_none())?;
                (source, true, writer, Some(adjacent))
            } else if root.join("master.key").try_exists()? {
                (
                    Self::open_test_library(&root, &path, password, false)?,
                    false,
                    None,
                    None,
                )
            } else {
                (
                    crate::storage::open(&root, &path, password)?,
                    false,
                    None,
                    None,
                )
            }
        };
        let marker = if using_original {
            None
        } else {
            library.remember_location(&path)?;
            fs::read(path.join("installation.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        };
        if let Some(marker) = &marker
            && marker["pendingAccess"] == true
        {
            access = true;
            let mut fields = serde_json::Map::new();
            for key in ["micId", "hotkey", "handsFreeHotkey"] {
                if marker[key].is_string() && library.settings()[key] != marker[key] {
                    fields.insert(key.into(), marker[key].clone());
                }
            }
            if !fields.is_empty() {
                library.update_settings(fields.into())?;
            }
        }
        let phase = if using_original {
            Phase::Library
        } else if access {
            Phase::Guide(crate::setup::Goal::Access)
        } else if welcome || marker.is_none() || library.settings()["onboarded"] != true {
            Phase::Welcome
        } else if library.settings()["modelsReviewed"] != true {
            Phase::Models
        } else {
            Phase::Library
        };
        let lang = if matches!(phase, Phase::Welcome | Phase::Guide(_)) {
            preferences::opening_language(marker.as_ref(), &locale)
        } else {
            match library.settings()["uiLanguage"].as_str() {
                Some("ru") => Language::Ru,
                Some("en") => Language::En,
                _ => preferences::opening_language(marker.as_ref(), &locale),
            }
        };
        #[cfg(feature = "test-channel")]
        let custom = explicit_profile || !cfg!(feature = "installed");
        let history = if using_original {
            Vec::new()
        } else {
            Library::library_history(&path)?
        };
        #[cfg(feature = "test-channel")]
        let local_workspace = Library::test_workspace(&path)?;
        let profile = Self {
            library,
            fresh: fresh && !using_original,
            size: bounds,
            explicit_profile,
            lang,
            phase,
            path,
            history,
            cli: None,
            cli_revision: None,
            _claim: claim,
            #[cfg(feature = "test-channel")]
            custom,
            #[cfg(feature = "test-channel")]
            writer: original_writer,
            #[cfg(feature = "test-channel")]
            original_path,
            #[cfg(feature = "test-channel")]
            local_workspace,
        };
        Ok(profile)
    }

    pub fn suspend_cli(&mut self) {
        self.cli = None;
        self.cli_revision = None;
    }

    pub fn refresh_cli(&mut self) -> Result<()> {
        let revision = self.library.revision();
        if self.cli_revision == Some(revision) {
            return Ok(());
        }
        self.cli_revision = Some(revision);
        let settings = self.library.settings();
        if self.library.is_preview()
            || !self.library.is_writable()
            || settings["cliEnabled"] != true
            || settings["onboarded"] != true
            || settings["modelsReviewed"] != true
        {
            self.cli = None;
        } else if let Some(server) = &mut self.cli {
            server.refresh(&self.library)?;
        } else {
            self.cli = Some(resona_cli::CliServer::start(&self.path, &self.library)?);
        }
        Ok(())
    }

    pub fn models(&self) -> PathBuf {
        self.path().join("models")
    }

    pub(crate) fn consume_whats_new(&self) -> bool {
        if self.phase != Phase::Library || self.using_original() {
            return false;
        }
        let file = self.path.join("installation.json");
        let Some(marker) = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        else {
            return false;
        };
        if !marker.is_object() || marker["pendingAccess"] == true {
            return false;
        }
        // Before 0.1.21 the marker did not include appVersion.
        if let Some(previous) = marker["appVersion"].as_str()
            && !semver::Version::parse(previous)
                .ok()
                .zip(semver::Version::parse(VERSION).ok())
                .is_some_and(|(previous, installed)| previous < installed)
        {
            return false;
        }
        self.marker(self.lang, false)
            .is_ok_and(|m| m.persist(file).is_ok())
    }

    fn marker(&self, lang: Language, access: bool) -> Result<tempfile::NamedTempFile> {
        let mut fields = serde_json::json!({"version":1,"appVersion":VERSION,"language":lang.code(),"pendingAccess":access});
        if access {
            for key in ["micId", "hotkey", "handsFreeHotkey"] {
                if let Some(value) = self.library.settings()[key].as_str()
                    && (key == "micId" || !value.is_empty())
                {
                    fields[key] = value.into();
                }
            }
        }
        let mut marker = tempfile::NamedTempFile::new_in(&self.path)?;
        serde_json::to_writer(&mut marker, &fields)?;
        Ok(marker)
    }

    pub(crate) fn prepare_import(
        &self,
        lang: Language,
    ) -> Result<(serde_json::Value, tempfile::NamedTempFile)> {
        let mut defaults = serde_json::json!({"onboarded": true, "modelsReviewed": true, "uiLanguage": lang.code()});
        preferences::initialize(self.library.settings(), &mut defaults, lang, true)?;
        Ok((defaults, self.marker(lang, false)?))
    }

    pub fn remember_access(&mut self, lang: Language) -> Result<()> {
        if !self.using_original() {
            self.marker(lang, true)?
                .persist(self.path.join("installation.json"))?;
        }
        Ok(())
    }

    pub fn initialize(&mut self, mut patch: serde_json::Value, lang: Language) -> Result<()> {
        let prefs = self.library.settings();
        preferences::initialize(prefs, &mut patch, lang, self.fresh)?;
        let marker = if self.using_original() {
            None
        } else {
            Some(self.marker(lang, false)?)
        };
        self.library.update_settings(patch)?;
        self.fresh = false;
        if let Some(marker) = marker {
            marker.persist(self.path.join("installation.json"))?;
        }
        self.lang = lang;
        Ok(())
    }

    pub(crate) fn using_original(&self) -> bool {
        #[cfg(feature = "test-channel")]
        {
            self.writer.is_some() || self.library.is_preview()
        }
        #[cfg(not(feature = "test-channel"))]
        {
            false
        }
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn custom(&self) -> bool {
        self.custom
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn yielding(&self) -> bool {
        self.writer
            .as_ref()
            .is_some_and(|writer| OriginalWriter::other_owner(&writer.profile))
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn original_profile(&self) -> Result<PathBuf> {
        self.original_path
            .clone()
            .map(Ok)
            .unwrap_or_else(|| adjacent_profile(&self.path))
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn select_local_workspace(&self, copy: bool) -> Result<()> {
        let local = Library::test_workspace(&self.path)?;
        anyhow::ensure!(local == self.local_workspace, "Library selection changed");
        if self.using_original() {
            Library::leave_original(&self.path, &self.original_profile()?, copy)?;
        } else if local.0 != copy {
            let path = local.1.context("Missing library selection")?;
            self.library.activate_previous_library(&self.path, &path)?;
        }
        Ok(())
    }

    #[cfg(feature = "test-channel")]
    pub(crate) fn select_workspace(&self, original: bool) -> Result<()> {
        if !original {
            return self.select_local_workspace(false);
        }
        let source = original_for(&self.path, self.explicit_profile)?;
        resona_library::select_preview(&self.path, &source, true)?;
        Ok(())
    }

    #[cfg(feature = "test-channel")]
    fn open_test_library(
        root: &Path,
        profile: &Path,
        password: Option<&str>,
        preview: bool,
    ) -> Result<Library> {
        anyhow::ensure!(
            PRODUCT == "Resona Test" && VERSION.contains("-beta."),
            "Invalid Test identity"
        );
        #[cfg(any(windows, target_os = "macos"))]
        let safe = keychain(profile)
            .ok()
            .map(|s| Box::new(s) as Box<dyn resona_library::Keychain + Send + Sync>);
        #[cfg(not(any(windows, target_os = "macos")))]
        let safe = None;
        let open = || Library::open_test(root, profile, safe, password, preview);
        Ok(if preview {
            open()?
        } else {
            Library::open_exclusive(root, open)?
        })
    }
    pub fn is_dark(&self, appearance: WindowAppearance) -> bool {
        match self.library.settings()["theme"].as_str() {
            Some("dark") => true,
            Some("light") => false,
            _ => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }
}
