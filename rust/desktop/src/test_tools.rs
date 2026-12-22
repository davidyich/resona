//! Compiled only for Resona Test. The command surface is the library view.
//! No CLI action or auxiliary window accepts these commands.
mod access;
mod panel;
#[cfg(test)]
mod tests;

use crate::{
    Page, Phase, Profile, Resona,
    editor::{Editor, EditorEvent},
    profile::{PRODUCT, VERSION},
};
use access::Access;
use anyhow::{Result, ensure};
use gpui::{prelude::*, *};
use serde_json::json;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Workspace {
    Test,
    Imported,
    Original,
}

impl Workspace {
    fn active(profile: &Profile) -> Self {
        if profile.using_original() {
            Self::Original
        } else if profile.local_workspace.0 {
            Self::Imported
        } else {
            Self::Test
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Switch(Workspace),
    Onboarding,
    Reset,
    Save,
    Clear,
    Create,
}

#[derive(Clone, Copy)]
struct Origin {
    library: bool,
    focused: bool,
    confirmed: bool,
    dirty: bool,
    working: bool,
}

pub(crate) fn test_identity(profile: &Profile) -> bool {
    PRODUCT == "Resona Test" && VERSION.contains("-beta.") && profile.original_profile().is_ok()
}

fn allow(profile: &Profile, action: Action, origin: Origin) -> Result<()> {
    ensure!(
        test_identity(profile) && origin.library,
        "Not the Test library window"
    );
    if matches!(
        action,
        Action::Switch(_) | Action::Onboarding | Action::Reset
    ) {
        ensure!(
            !origin.dirty && !origin.working,
            "Finish pending changes before switching libraries"
        );
    }
    if !matches!(action, Action::Switch(_)) {
        let prefs = profile.library.settings();
        ensure!(
            prefs["onboarded"] == true && prefs["modelsReviewed"] == true,
            "Finish setup first"
        );
    }
    if matches!(action, Action::Onboarding | Action::Reset) {
        ensure!(
            origin.focused
                && origin.confirmed
                && Workspace::active(profile) == Workspace::Test
                && !profile.path().join("preview-library").try_exists()?,
            "Confirm in the Test library"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn reset_permissions(profile: &Profile) -> Result<()> {
    if cfg!(test) || profile.custom() {
        return Ok(());
    }
    let path = std::env::current_exe()?;
    let Some(contents) = path.parent().and_then(|p| p.parent()) else {
        return Ok(());
    };
    let plist = contents.join("Info.plist");
    if !plist.is_file() {
        return Ok(());
    }
    let identity = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(plist)
        .output()?;
    let id = crate::profile::APP_ID;
    ensure!(
        identity.status.success() && String::from_utf8_lossy(&identity.stdout).trim() == id,
        "Invalid Test identity"
    );
    for service in [
        "Microphone",
        "ScreenCapture",
        "Accessibility",
        "ListenEvent",
    ] {
        let status = std::process::Command::new("/usr/bin/tccutil")
            .args(["reset", service, id])
            .status()?;
        ensure!(status.success(), "Could not reset Test permission");
    }
    Ok(())
}

fn apply(profile: &mut Profile, action: Action, origin: Origin, token: &str) -> Result<()> {
    allow(profile, action, origin)?;
    let access = Access::new(profile);
    match action {
        Action::Switch(Workspace::Imported) => profile.select_local_workspace(true)?,
        Action::Switch(target) => profile.select_workspace(target == Workspace::Original)?,
        Action::Onboarding => {
            access::remove(&profile.path().join("setupGuide.json"))?;
            profile
                .library
                .update_settings(json!({"onboarded":false,"modelsReviewed":false}))?;
        }
        Action::Reset => {
            access::clear_cache(profile.path())?;
            #[cfg(target_os = "macos")]
            reset_permissions(profile)?;
            access.clear()?;
        }
        Action::Save => {
            ensure!(Access::valid(token), "Check your GitHub token.");
            access::clear_cache(profile.path())?;
            #[cfg(any(windows, target_os = "macos"))]
            {
                let keychain = crate::profile::keychain(profile.path())?;
                access.save(token, &keychain)?;
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            anyhow::bail!("System key storage is unavailable.");
        }
        Action::Clear => {
            access::clear_cache(profile.path())?;
            access.clear()?;
        }
        Action::Create => (),
    }
    Ok(())
}

pub(crate) fn clear_update_access(profile: &Profile) -> Result<()> {
    ensure!(
        test_identity(profile) && !profile.using_original() && (!cfg!(test) || profile.custom()),
        "Invalid Test profile"
    );
    Access::new(profile).clear()
}

pub(crate) fn update_token(profile: &Profile) -> Result<Option<String>> {
    ensure!(test_identity(profile), "Invalid Test identity");
    let access = Access::new(profile);
    if !access.saved() {
        return Ok(None);
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        access.token(&crate::profile::keychain(profile.path())?)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        anyhow::bail!("System key storage is unavailable.")
    }
}

pub struct TestTools {
    window: WindowId,
    selected: Workspace,
    confirm: Option<Action>,
    token: Entity<Editor>,
    replacing: bool,
    saved: bool,
    restarting: bool,
    yielding: bool,
    focus: FocusHandle,
}

impl TestTools {
    pub(crate) fn select_current(&mut self, profile: &Profile) {
        self.selected = Workspace::active(profile);
    }

    pub(crate) fn is_library(&self, id: WindowId) -> bool {
        id == self.window
    }
    pub fn new(profile: &Profile, win: &mut Window, cx: &mut Context<Resona>) -> Self {
        let label = profile.lang.t("Токен для обновлений", "Update token");
        let token = cx.new(|cx| {
            Editor::new(String::new(), label.to_owned(), false, cx)
                .label(label)
                .sensitive()
        });
        cx.subscribe_in(&token, win, |app, _, event, win, cx| match event {
            EditorEvent::Submit => app.run_test_action(Action::Save, win, cx),
            EditorEvent::Escape => app.close_token(win, cx),
            EditorEvent::Change => cx.notify(),
        })
        .detach();
        if profile.using_original() && !profile.library.is_preview() && !cfg!(test) {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let Ok(stop) = this.update(cx, |app, cx| {
                        if app.profile.yielding() {
                            app.test_tools.yielding = true;
                            cx.notify();
                        }
                        if app.test_tools.yielding && !app.test_working() {
                            if !app.can_close(cx) {
                                return false;
                            }
                            app.restart_test(cx);
                            return true;
                        }
                        false
                    }) else {
                        break;
                    };
                    if stop {
                        break;
                    }
                }
            })
            .detach();
        }
        Self {
            window: win.window_handle().window_id(),
            selected: Workspace::active(profile),
            confirm: None,
            token,
            replacing: false,
            saved: Access::new(profile).saved(),
            restarting: false,
            yielding: false,
            focus: cx.focus_handle(),
        }
    }
}

impl Resona {
    fn test_working(&self) -> bool {
        self.busy()
            || self.erase.busy()
            || self.asr.is_some()
            || self.chat.busy()
            || self.schedule.busy()
            || self.calendar.summary_busy()
            || self.models.progress().is_some()
            || self.updates.busy()
            || self.archive.busy()
            || self.storage.busy()
            || self.test_tools.restarting
    }
    fn test_dirty(&self, cx: &App) -> bool {
        self.pending_note.is_some()
            || self.inline.is_some()
            || self.editing.is_some()
            || self.provider_dirty(cx)
            || !self.test_tools.token.read(cx).value().is_empty()
    }

    fn restart_test(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        self.test_tools.restarting = true;
        crate::erase::request_relaunch();
        cx.quit();
    }

    pub(crate) fn clear_draft_token(&mut self, cx: &mut Context<Self>) {
        self.test_tools.replacing = false;
        self.test_tools
            .token
            .update(cx, |field, cx| field.set_value(String::new(), cx));
    }

    pub(crate) fn close_token(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.clear_draft_token(cx);
        self.focus.focus(win, cx);
        cx.notify();
    }

    pub(crate) fn close_test_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.test_tools.confirm.take().is_none() {
            return false;
        }
        self.focus.focus(win, cx);
        cx.notify();
        true
    }

    pub(crate) fn switch_workspace(
        &mut self,
        original: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_test_action(
            Action::Switch(if original {
                Workspace::Original
            } else {
                Workspace::Test
            }),
            win,
            cx,
        );
    }

    fn run_test_action(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        let window = win.window_handle();
        if win.root::<Resona>().flatten().is_none() {
            return;
        }
        let token_action = matches!(action, Action::Save | Action::Clear | Action::Create);
        let library = self.test_tools.is_library(window.window_id())
            && ((self.phase == Phase::Library
                && ((!token_action
                    && self.page == Page::Settings
                    && matches!(self.help, crate::help::Help::Closed))
                    || (token_action
                        && self.updates.access_visible()
                        && matches!(self.help, crate::help::Help::Updates))))
                || (matches!(action, Action::Switch(_)) && self.phase == Phase::Welcome));
        if !library || self.test_tools.restarting || self.test_tools.yielding {
            return;
        }
        if token_action && self.updates.busy() {
            return;
        }
        let origin = Origin {
            library,
            focused: win.is_window_active(),
            confirmed: self.test_tools.confirm == Some(action),
            dirty: self.test_dirty(cx),
            working: self.test_working(),
        };
        let value = self.test_tools.token.read(cx).value().trim();
        if action == Action::Save && !Access::valid(value) {
            self.error = Some(
                self.lang
                    .t("Проверьте токен GitHub.", "Check your GitHub token.")
                    .into(),
            );
            cx.notify();
            return;
        }
        if let Err(error) = apply(&mut self.profile, action, origin, value) {
            self.error = Some(if action == Action::Switch(Workspace::Original) {
                self.lang.t("Библиотека Resona недоступна. Откройте обычную Resona на этом компьютере и проверьте папку библиотеки.","The Resona library is unavailable. Open the regular Resona app on this computer and check the library folder.").to_owned()
            } else if matches!(action, Action::Switch(_)) {
                self.lang.t("Не удалось открыть выбранную библиотеку. Проверьте доступ к её папке и закройте другие окна Resona.", "Could not open this library. Check its folder and close any other Resona windows.").to_owned()
            } else {
                error.to_string()
            });
            cx.notify();
            return;
        }
        match action {
            Action::Create => cx.open_url("https://github.com/settings/personal-access-tokens/new"),
            Action::Save | Action::Clear => {
                self.test_tools.saved = Access::new(&self.profile).saved();
                self.updates = Default::default();
                self.close_token(win, cx);
            }
            _ => self.restart_test(cx),
        }
        cx.notify();
    }
}
