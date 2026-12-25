mod manager;
mod operation;
pub(crate) mod source;
#[cfg(test)]
mod tests;
mod view;
use crate::{Language, Resona, editor::Editor, style::icon};
use gpui::{prelude::*, *};
use resona_library::{Error, ImportSource, Library, Result};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone)]
enum Operation {
    Encrypt,
    Decrypt,
    Remember,
    Done,
    FindImport,
    ChooseImport,
    Import(ImportSource),
    Previous(PathBuf),
    Move {
        selected: PathBuf,
        destination: PathBuf,
        app_dir: PathBuf,
    },
}

pub struct StoragePanel {
    pub(crate) welcome_import: bool,
    root: FocusHandle,
    cancel: FocusHandle,
    apply: FocusHandle,
    copy: FocusHandle,
    other_folder: FocusHandle,
    complete: FocusHandle,
    return_to: Option<FocusHandle>,
    refocus: bool,
    scroll: ScrollHandle,
    scrollbar: crate::scrollbar::Scrollbar,
    dialog: Option<Operation>,
    manager: Option<manager::Manager>,
    active: bool,
    copied: bool,
    error: Option<String>,
    notice: Option<String>,
    password: Option<Entity<Editor>>,
    upgrade: Option<source::Upgrade>,
    import_task: Option<Task<()>>,
}

impl StoragePanel {
    pub fn new(cx: &App) -> Self {
        Self {
            welcome_import: false,
            root: cx.focus_handle(),
            cancel: cx.focus_handle(),
            apply: cx.focus_handle(),
            copy: cx.focus_handle(),
            other_folder: cx.focus_handle(),
            complete: cx.focus_handle(),
            return_to: None,
            refocus: false,
            scroll: ScrollHandle::new(),
            scrollbar: Default::default(),
            dialog: None,
            manager: None,
            active: false,
            copied: false,
            error: None,
            notice: None,
            password: None,
            upgrade: None,
            import_task: None,
        }
    }

    pub fn open(&self) -> bool {
        self.dialog.is_some() || self.manager.is_some()
    }

    pub fn editing_password(&self, win: &Window, cx: &App) -> bool {
        self.password
            .as_ref()
            .is_some_and(|field| field.focus_handle(cx).is_focused(win))
    }

    pub fn prepare(&mut self, fallback: &FocusHandle, win: &mut Window, cx: &mut App) {
        if !self.open() {
            if let Some(previous) = self.return_to.take() {
                previous.focus(win, cx);
            }
            return;
        }
        let entering = std::mem::take(&mut self.refocus) || self.return_to.is_none();
        if entering {
            self.return_to
                .get_or_insert_with(|| win.focused(cx).unwrap_or_else(|| fallback.clone()));
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        if self.busy() {
            self.root.focus(win, cx);
        } else if entering || self.root.is_focused(win) || !self.root.contains_focused(win, cx) {
            if self.dialog.is_none()
                && let Some(manager) = &self.manager
            {
                manager.focus.focus(win, cx);
            } else if let Some(field) = &self.password {
                field.focus_handle(cx).focus(win, cx);
            } else if matches!(
                self.dialog,
                Some(Operation::Done | Operation::FindImport | Operation::ChooseImport)
            ) {
                self.apply.focus(win, cx);
            } else {
                self.cancel.focus(win, cx);
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.active
    }
    pub fn dismiss(&mut self) -> bool {
        if self.active {
            return true;
        }
        self.error = None;
        self.password = None;
        self.upgrade = None;
        self.import_task = None;
        if self.dialog.take().is_some() {
            self.refocus = self.manager.is_some();
            true
        } else {
            self.manager.take().is_some()
        }
    }
}

/// Never erase anything the user copied after Resona's password.
pub(crate) fn copy_password(secret: String, cx: &mut App) {
    let fingerprint = Sha256::digest(secret.as_bytes());
    cx.write_to_clipboard(ClipboardItem::new_string(secret));
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(60))
            .await;
        cx.update(|cx| {
            if cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .is_some_and(|text| Sha256::digest(text.as_bytes()) == fingerprint)
            {
                cx.write_to_clipboard(ClipboardItem::new_string(String::new()))
            }
        });
    })
    .detach();
}

#[cfg(all(test, feature = "gpu-probe"))]
mod password_test {
    use super::copy_password;
    use gpui::{ClipboardItem, TestAppContext};
    use std::time::Duration;

    // TestAppContext uses an in-memory clipboard and a deterministic clock.
    #[gpui::test]
    fn expire_only_unchanged_password(cx: &mut TestAppContext) {
        let advance = |ms| {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(ms));
            cx.run_until_parked();
        };
        let text = || cx.read_from_clipboard().and_then(|item| item.text());
        cx.update(|app| copy_password("Синтетический пароль".into(), app));
        advance(59_999);
        assert_eq!(text().as_deref(), Some("Синтетический пароль"));
        advance(1);
        assert!(text().is_none());
        cx.update(|app| copy_password("second".into(), app));
        advance(30_000);
        cx.update(|app| copy_password("third".into(), app));
        advance(30_000);
        assert_eq!(text().as_deref(), Some("third"));
        cx.write_to_clipboard(ClipboardItem::new_string("Another document".into()));
        advance(30_000);
        assert_eq!(text().as_deref(), Some("Another document"));
    }
}

/// The profile lease must already be held. Do not initialize a key before a
/// password has authenticated the source, including for a relocated library.
pub fn open(
    root: &Path,
    profile: &Path,
    password: Option<&str>,
    _installed_profile: bool,
) -> Result<Library> {
    Library::open_exclusive(root, || {
        // Before Electron 0.1.20 a vault had no marker. Use the existing
        // device binding before remember_location creates one, and keep the
        // same binding after restart. Never create a key during discovery.
        #[cfg(all(
            feature = "installed",
            not(feature = "test-channel"),
            any(windows, target_os = "macos")
        ))]
        if _installed_profile
            && password.is_none()
            && crate::profile::electron_import_profile(false).as_deref() == Some(profile)
            && root.join("master.key").try_exists()?
            && !Library::is_imported_copy(profile)?
        {
            let source = ImportSource::from_folder(profile)?;
            if source.root() != root.canonicalize()? {
                return Err(Error::Changed);
            }
            #[cfg(windows)]
            let safe = resona_library::WindowsKeychain::for_electron_import(profile, &source)?;
            #[cfg(target_os = "macos")]
            let safe = resona_library::MacKeychain::for_electron_import(profile, &source)?;
            return Library::open_with_keychain(root, &safe, true);
        }
        let opened = open_writer(root, profile, password);
        #[cfg(all(
            target_os = "macos",
            feature = "installed",
            not(feature = "test-channel")
        ))]
        if _installed_profile
            && password.is_none()
            && matches!(opened, Err(Error::Locked))
            && let Some(electron) = crate::profile::electron_import_profile(false)
        {
            // Copies made before the Keychain account fix can still contain
            // the original device envelope. Keep the same writer lease.
            return resona_library::MacKeychain::open_electron_copy(profile, root, &electron);
        }
        opened
    })
}

fn open_writer(root: &Path, profile: &Path, password: Option<&str>) -> Result<Library> {
    if let Some(password) = password {
        return Library::open_writable_with_password(root, password);
    }
    if root.join("master.key").try_exists()? {
        #[cfg(windows)]
        if let Ok(safe) = resona_library::WindowsKeychain::for_profile(profile) {
            return Library::open_with_keychain(root, &safe, true);
        }
        #[cfg(target_os = "macos")]
        if let Ok(safe) = resona_library::MacKeychain::for_profile(profile, crate::profile::PRODUCT)
        {
            return Library::open_with_keychain(root, &safe, true);
        }
    }
    Library::open_writable(root)
}
