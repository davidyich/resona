//! Cleanup commands only originate in the main library's Data tab. Preserve
//! the original launch arguments across restarts, including isolated profiles.
mod cleanup;
#[cfg(test)]
mod tests;
mod view;
#[cfg(all(test, windows))]
pub(crate) use tests::exercise;

use crate::{
    Page, Phase, Profile, Resona,
    editor::{Editor, EditorEvent},
    settings::Tab,
    style::Language,
};
use anyhow::{Result, ensure};
use cleanup::Target;
use gpui::{prelude::*, *};
use resona_audio::speech::ModelId;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

static RELAUNCH: AtomicBool = AtomicBool::new(false);

pub(crate) fn request_relaunch() {
    if !cfg!(test) {
        RELAUNCH.store(true, Ordering::Release);
    }
}
#[cfg(target_os = "macos")]
const RESTART_PARENT: &str = "RESONA_RELAUNCH_PARENT";

#[cfg(target_os = "macos")]
pub(crate) fn wait_for_relaunch_parent() {
    let Some(pid) = std::env::var(RESTART_PARENT)
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    else {
        return;
    };
    // The old instance can still be releasing the profile and library leases.
    // A restart must not be forwarded to the process that is quitting.
    for _ in 0..100 {
        if resona_platform::owner_exited(pid) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
pub(crate) fn relaunch_if_requested() -> Result<()> {
    if !cfg!(test) && RELAUNCH.swap(false, Ordering::AcqRel) {
        let args = std::env::args_os()
            .skip(1)
            .filter(|v| v != "--onboarding" && v != "--setup-access");
        let mut command = std::process::Command::new(std::env::current_exe()?);
        #[cfg(target_os = "macos")]
        command
            .env(RESTART_PARENT, std::process::id().to_string())
            .env_remove("RESONA_STABLE_UPDATE_RECEIPT")
            .env_remove("RESONA_TEST_UPDATE_RECEIPT");
        command.args(args).spawn()?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Models,
    Application,
    All,
}

fn phrase(l: Language) -> &'static str {
    l.t("Стереть мои данные", "Erase my data")
}

struct Selection {
    action: Action,
    library: PathBuf,
    revision: u64,
    language: Language,
}

impl Selection {
    fn new(profile: &Profile, action: Action, language: Language) -> Self {
        Self {
            action,
            library: profile.library.root().to_owned(),
            revision: profile.library.revision(),
            language,
        }
    }
    fn matches(&self, profile: &Profile, language: Language, text: &str) -> bool {
        self.language == language
            && profile.library.root() == self.library
            && self.revision == profile.library.revision()
            && (self.action != Action::All || text == phrase(language))
    }
}

struct Confirmation {
    selection: Selection,
    input: Entity<Editor>,
    focus: FocusHandle,
    cancel: FocusHandle,
    confirm: FocusHandle,
    error: Option<String>,
}

pub(crate) struct Erase {
    window: WindowId,
    dialog: Option<Confirmation>,
    active: bool,
    notice: Option<&'static str>,
}

impl Erase {
    pub(crate) fn new(win: &Window) -> Self {
        Self {
            window: win.window_handle().window_id(),
            dialog: None,
            active: false,
            notice: None,
        }
    }
    pub(crate) fn open(&self) -> bool {
        self.dialog.is_some()
    }
    pub(crate) fn busy(&self) -> bool {
        self.active
    }
}

fn primary(profile: &Profile) -> bool {
    #[cfg(feature = "test-channel")]
    if crate::profile::PRODUCT != "Resona Test"
        || !crate::profile::VERSION.contains("-beta.")
        || profile.original_profile().is_err()
    {
        return false;
    }
    let settings = profile.library.settings();
    !profile.using_original()
        && !profile.library.is_preview()
        && profile.library.is_writable()
        && settings["onboarded"] == true
        && settings["modelsReviewed"] == true
}

fn prepare_reset(profile: &Profile) -> Result<()> {
    ensure!(
        primary(profile) && (!cfg!(test) || profile.explicit_profile),
        "Invalid profile"
    );
    crate::updates::clear_cache(profile.path())?;
    #[cfg(feature = "test-channel")]
    {
        profile.library.forget_test_unlock(profile.path())?;
        crate::test_tools::clear_update_access(profile)?;
    }
    Ok(())
}

impl Resona {
    fn cleanup_origin(&self, win: &Window) -> bool {
        win.window_handle().window_id() == self.erase.window
            && win.root::<Self>().flatten().is_some()
            && self.phase == Phase::Library
            && self.page == Page::Settings
            && self.settings_tab == Tab::Data
            && matches!(self.help, crate::help::Help::Closed)
    }
    fn cleanup_available(&self, action: Action) -> bool {
        if self.erase.busy()
            || self.voice_blocked()
            || self.media.speech.busy()
            || self.storage.busy()
            || self.archive.busy()
            || self.analysis_busy()
            || self.chat.busy()
            || self.schedule.busy()
            || self.calendar.summary_busy()
            || self.updates.busy()
            || !primary(&self.profile)
        {
            return false;
        }
        match action {
            Action::All => true,
            Action::Models => self
                .models
                .available()
                .iter()
                .any(|m| m.id != ModelId::Openai && m.installed),
            Action::Application => Target::can_uninstall(&self.profile),
        }
    }

    fn ask_cleanup(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        if !self.cleanup_origin(win)
            || !self.cleanup_available(action)
            || self.erase.open()
            || !self.commit_inline(cx)
            || !self.flush_note(cx)
        {
            return;
        }
        let input = cx.new(|cx| {
            Editor::new(String::new(), String::new(), false, cx).label(self.lang.t(
                "Введите фразу для подтверждения",
                "Enter the confirmation phrase",
            ))
        });
        cx.subscribe_in(&input, win, |app, _, event, win, cx| match event {
            EditorEvent::Escape => {
                app.close_erase(win, cx);
            }
            EditorEvent::Change => cx.notify(),
            // The destructive command requires a separate button activation.
            EditorEvent::Submit => (),
        })
        .detach();
        let focus = cx.focus_handle();
        let cancel = cx.focus_handle();
        if action == Action::All {
            input.focus_handle(cx).focus(win, cx);
        } else {
            cancel.focus(win, cx);
        }
        self.erase.notice = None;
        self.erase.dialog = Some(Confirmation {
            selection: Selection::new(&self.profile, action, self.lang),
            input,
            focus,
            cancel,
            confirm: cx.focus_handle(),
            error: None,
        });
        cx.notify();
    }
    pub(crate) fn close_erase(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.erase.active {
            return true;
        }
        if self.erase.dialog.take().is_none() {
            return false;
        }
        self.focus.focus(win, cx);
        cx.notify();
        true
    }
    fn confirmed_cleanup(&self, cx: &App) -> bool {
        self.erase.dialog.as_ref().is_some_and(|d| {
            self.cleanup_available(d.selection.action)
                && d.selection
                    .matches(&self.profile, self.lang, d.input.read(cx).value())
        })
    }

    fn cleanup_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.erase.dialog.as_ref() else {
            return;
        };
        if self.erase.active {
            cx.stop_propagation();
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.close_erase(win, cx);
            }
            "tab" => {
                let mut options = Vec::with_capacity(3);
                if dialog.selection.action == Action::All {
                    options.push(dialog.input.focus_handle(cx));
                }
                options.push(dialog.cancel.clone());
                if self.confirmed_cleanup(cx) {
                    options.push(dialog.confirm.clone());
                }
                let step = if event.keystroke.modifiers.shift {
                    options.len() - 1
                } else {
                    1
                };
                let next = options
                    .iter()
                    .position(|f| f.is_focused(win))
                    .map_or(0, |i| (i + step) % options.len());
                options[next].focus(win, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn apply_cleanup(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.cleanup_origin(win)
            || !win.is_window_active()
            || !self.confirmed_cleanup(cx)
            || cfg!(test)
        {
            return;
        }
        let Some(dialog) = self.erase.dialog.as_mut() else {
            return;
        };
        let action = dialog.selection.action;
        let mut prepare = || -> Result<_> {
            let target = Target::new(&self.profile, action)?;
            if action == Action::All {
                prepare_reset(&self.profile)?;
            }
            if action != Action::Models {
                self.startup.reset(self.lang)?;
            }
            let writer = self.profile.library.take_writer()?;
            Ok((target, writer))
        };
        let (target, mut writer) = match prepare() {
            Ok(job) => job,
            Err(error) => {
                dialog.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.profile.suspend_cli();
        self.transport = None;
        self.erase.active = true;
        dialog.error = None;
        dialog.focus.focus(win, cx);
        let pool = self.media.speech.dictation_pool();
        let job = cx.background_spawn(async move {
            pool.release();
            let result = if action == Action::All {
                target.erase(&mut writer)
            } else {
                target.recycle(resona_audio::speech::recycle_directory)
            };
            (writer, result)
        });
        cx.spawn_in(win,async move |this,cx|{
            let (writer,result)=job.await;
            cx.update(|win,cx|this.update(cx,|app,cx|{
                app.profile.library=writer;
                app.erase.active=false;
                match result{
                    Ok(()) if action==Action::Models=>{
                        app.close_erase(win,cx);
                        app.refresh_models();
                        app.erase.notice=Some(app.lang.t("Модели перемещены в корзину","Models moved to trash"));
                    }
                    Ok(())=>{
                        if action==Action::All {request_relaunch();}
                        cx.quit();
                    }
                    Err(error)=>{
                        app.refresh_models();
                        if let Some(dialog)=&mut app.erase.dialog{
                            dialog.error=Some(if app.profile.library.is_writable(){error.to_string()} else {
                                app.lang.t("Не все файлы удалось удалить или восстановить. Библиотека доступна только для чтения.","Some files could not be removed or restored. The library is read-only.").to_owned()
                            });
                        }
                    }
                }
                cx.notify();
            }))?
        }).detach_and_log_err(cx);
        cx.notify();
    }
}
