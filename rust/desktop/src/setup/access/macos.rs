//! Match desktop/system.ts. Input Monitoring and Accessibility each have their
//! own first request. Passive focus checks must never display a system prompt.
use super::{Field, Issue};
use resona_audio::capture::query::Access;

#[cfg(target_os = "macos")]
mod view;

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Prompts {
    screen: bool,
    input: bool,
    accessibility: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    None,
    Request,
    Pane(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Repair {
    Mic,
    System,
    Input,
    Accessibility,
}

impl Repair {
    pub(super) fn missing(
        field: Field,
        audio: Option<&Access>,
        keys: Option<Issue>,
    ) -> Option<Self> {
        match field {
            Field::Mic if audio.is_some_and(|access| access.mic == "denied") => Some(Self::Mic),
            Field::System if audio.is_some_and(|access| !access.system) => Some(Self::System),
            Field::Keys if keys == Some(Issue::Input) => Some(Self::Input),
            Field::Keys if keys == Some(Issue::Accessibility) => Some(Self::Accessibility),
            _ => None,
        }
    }

    pub(super) fn service(self) -> &'static str {
        match self {
            Self::Mic => "Microphone",
            Self::System => "ScreenCapture",
            Self::Input => "ListenEvent",
            Self::Accessibility => "Accessibility",
        }
    }

    fn pane(self) -> &'static str {
        match self {
            Self::Mic => super::super::audio::audio_settings(true, true),
            Self::System => super::super::audio::audio_settings(true, false),
            Self::Input => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
            }
            Self::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn field(self) -> Field {
        match self {
            Self::Mic => Field::Mic,
            Self::System => Field::System,
            Self::Input | Self::Accessibility => Field::Keys,
        }
    }
}

impl Prompts {
    #[cfg(target_os = "macos")]
    fn requested(self, field: Field, issue: Option<Issue>) -> bool {
        match (field, issue) {
            (Field::System, _) => self.screen,
            (Field::Keys, Some(Issue::Input)) => self.input,
            (Field::Keys, Some(Issue::Accessibility)) => self.accessibility,
            _ => false,
        }
    }

    fn first(seen: &mut bool, url: &'static str) -> Action {
        if std::mem::replace(seen, true) {
            Action::Pane(url)
        } else {
            Action::Request
        }
    }

    pub(super) fn decide(
        &mut self,
        explicit: Option<Field>,
        access: Option<&Access>,
        issue: Option<Issue>,
    ) -> Action {
        use Action::{None as Skip, Pane, Request};
        match explicit {
            Some(Field::Mic) => match access.map(|a| a.mic.as_str()) {
                Some("not-determined") => Request,
                Some("restricted" | "denied") => Pane(Repair::Mic.pane()),
                _ => Skip,
            },
            Some(Field::System) if access.is_some_and(|a| !a.system) => {
                Self::first(&mut self.screen, Repair::System.pane())
            }
            Some(Field::Keys) => match issue {
                Some(Issue::Input) => Self::first(&mut self.input, Repair::Input.pane()),
                Some(Issue::Accessibility) => {
                    Self::first(&mut self.accessibility, Repair::Accessibility.pane())
                }
                _ => Skip,
            },
            _ => Skip,
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::{Action, Field, Issue, Prompts, Repair};
    use crate::{
        Resona,
        media::helper,
        setup::{Phase, Signal, Step},
    };
    use gpui::{Context, Window, prelude::*};
    use resona_audio::capture::query;
    use std::{
        path::{Path, PathBuf},
        process::Command,
        sync::OnceLock,
        time::Duration,
    };

    const APPLICATIONS: &str = "/Applications";

    pub(super) fn bundle() -> Option<&'static Path> {
        static BUNDLE: OnceLock<Option<PathBuf>> = OnceLock::new();
        BUNDLE
            .get_or_init(|| {
                let exe = std::env::current_exe().ok()?;
                let contents = exe.parent()?.parent()?;
                let app = contents.parent()?;
                (app.extension().is_some_and(|ext| ext == "app")
                    && contents.join("Info.plist").is_file())
                .then(|| app.to_owned())
            })
            .as_deref()
    }

    fn verify_identity(app: &Path) -> anyhow::Result<()> {
        let output = Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist"))
            .output()?;
        anyhow::ensure!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).trim() == crate::profile::APP_ID,
            "Could not verify the current Resona application"
        );
        Ok(())
    }

    struct Outcome {
        audio: Option<query::Access>,
        keys: Option<Issue>,
        action: Action,
        prompts: Prompts,
    }

    fn query_permissions(
        field: Option<Field>,
        check_keys: bool,
        mut prompts: Prompts,
        repair: Option<Repair>,
    ) -> anyhow::Result<Outcome> {
        let mut audio = if field == Some(Field::Keys) {
            None
        } else {
            Some(query::access(&helper("capture")?)?)
        };
        let mut keys = if check_keys {
            helper("keys").map_or(Some(Issue::Failed), |path| {
                resona_dictation::probe(&path, false)
            })
        } else {
            None
        };
        let mut action = prompts.decide(field, audio.as_ref(), keys);
        if let Some(target) = repair
            .filter(|target| Repair::missing(target.field(), audio.as_ref(), keys) == Some(*target))
        {
            let app = bundle()
                .filter(|app| app.starts_with(APPLICATIONS))
                .ok_or_else(|| anyhow::anyhow!("Open Resona from Applications"))?;
            verify_identity(app)?;
            let status = Command::new("/usr/bin/tccutil")
                .args(["reset", target.service(), crate::profile::APP_ID])
                .status()?;
            anyhow::ensure!(status.success(), "Could not reset the selected permission");
            action = Action::Request;
        } else if repair.is_some() {
            // The grant may already have changed in System Settings.
            action = Action::None;
        }
        if action == Action::Request {
            match field {
                Some(Field::Mic) => {
                    let _ = resona_platform::permissions::request_microphone()?;
                    audio = Some(query::access(&helper("capture")?)?);
                }
                Some(Field::System) => {
                    let path = helper("capture")?;
                    let _ = query::request_system(&path)?;
                    audio = Some(query::access(&path)?);
                }
                Some(Field::Keys) => keys = resona_dictation::probe(&helper("keys")?, true),
                None => {}
            }
            if let Some(target) = repair.filter(|target| {
                Repair::missing(target.field(), audio.as_ref(), keys) == Some(*target)
            }) {
                action = Action::Pane(target.pane());
            }
        }
        Ok(Outcome {
            audio,
            keys,
            action,
            prompts,
        })
    }

    impl Resona {
        pub(in crate::setup) fn mac_permissions_enabled(&self) -> bool {
            !cfg!(test) && !self.profile.explicit_profile && bundle().is_some()
        }

        pub(in crate::setup) fn mac_outside_applications(&self) -> bool {
            self.mac_permissions_enabled()
                && bundle().is_some_and(|app| !app.starts_with(APPLICATIONS))
        }

        pub(super) fn mac_reveal(&mut self, cx: &mut Context<Self>) {
            if let Some(app) = bundle().filter(|_| self.mac_permissions_enabled())
                && let Err(error) = Command::new("/usr/bin/open").arg("-R").arg(app).spawn()
            {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }

        fn mac_can_relaunch(&mut self, cx: &mut Context<Self>) -> bool {
            self.mac_permissions_enabled()
                && !self.guide.pending()
                && !self.busy()
                && !self.updates.busy()
                && !self.analysis_busy()
                && self.can_close(cx)
        }

        pub(in crate::setup) fn mac_restart(&mut self, cx: &mut Context<Self>) {
            if self.mac_can_relaunch(cx) {
                crate::erase::request_relaunch();
                cx.quit();
            }
        }

        pub(super) fn mac_copy_to_applications(&mut self, cx: &mut Context<Self>) {
            let Some(app) = bundle().filter(|_| self.mac_outside_applications()) else {
                return;
            };
            if !self.mac_can_relaunch(cx) {
                return;
            }
            self.guide.access.requesting = true;
            let serial = self.guide.serial;
            let task = cx.background_spawn(async move {
                verify_identity(app)?;
                let name = format!("{}.app", crate::profile::PRODUCT);
                let destination = Path::new(APPLICATIONS).join(&name);
                match destination.symlink_metadata() {
                    Ok(_) => anyhow::bail!("Resona is already in Applications"),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                let stage = tempfile::tempdir_in(APPLICATIONS)?;
                let staged = stage.path().join(name);
                let status = Command::new("/usr/bin/ditto")
                    .arg(app)
                    .arg(&staged)
                    .status()?;
                anyhow::ensure!(status.success(), "Could not copy Resona to Applications");
                verify_identity(&staged)?;
                resona_platform::mac_update::install_new(&staged, &destination)?;
                anyhow::Ok(destination)
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    if app.guide.serial != serial {
                        return;
                    }
                    app.guide.access.requesting = false;
                    match result.and_then(launch_after_exit) {
                        Ok(()) => cx.quit(),
                        Err(error) => app.error = Some(error.to_string()),
                    }
                    cx.notify();
                })
            })
            .detach_and_log_err(cx);
            cx.notify();
        }

        pub(in crate::setup) fn mac_needs_audio_permission(&self, mic: bool) -> bool {
            let signal = if mic {
                self.guide.mic
            } else {
                self.guide.system
            };
            self.mac_permissions_enabled()
                && !signal.ready()
                && self.guide.access.mac_audio.as_ref().is_some_and(|audio| {
                    if mic {
                        audio.mic != "granted"
                    } else {
                        !audio.system
                    }
                })
        }

        pub(in crate::setup) fn mac_needs_key_permission(&self) -> bool {
            self.mac_permissions_enabled()
                && !self.shortcuts_reserved()
                && (self.mac_outside_applications()
                    || matches!(
                        self.guide.access.keys,
                        Some(Issue::Input | Issue::Accessibility)
                    ))
        }

        fn access_visible(&self) -> bool {
            self.in_access_settings()
                || matches!(self.phase, Phase::Guide(_))
                    && matches!(
                        self.guide.step,
                        Step::MicAccess | Step::Mic | Step::System | Step::Keys
                    )
        }

        // macOS may still report the old grant immediately after switching
        // back from Settings. Match the two passive checks in access-guide.
        pub(crate) fn recheck_after_activation(
            &mut self,
            win: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if !self.mac_permissions_enabled() || !self.access_visible() {
                return;
            }
            let serial = self.guide.serial;
            let clock = cx.background_executor().clone();
            self.guide.access.recheck = Some(cx.spawn_in(win, async move |this, cx| {
                for delay in [300, 1200] {
                    clock.timer(Duration::from_millis(delay)).await;
                    let Ok(Ok(true)) = cx.update(|win, cx| {
                        this.update(cx, |app, cx| {
                            if !win.is_window_active()
                                || app.guide.serial != serial
                                || !app.access_visible()
                            {
                                return false;
                            }
                            app.refresh_access_on_focus(cx);
                            true
                        })
                    }) else {
                        break;
                    };
                }
            }));
        }

        pub(crate) fn refresh_access_on_focus(&mut self, cx: &mut Context<Self>) {
            if self.access_visible() {
                self.read_permissions(None, None, cx);
            }
        }

        pub(in crate::setup::access) fn mac_request(
            &mut self,
            field: Field,
            cx: &mut Context<Self>,
        ) {
            if !self.mac_outside_applications() {
                self.read_permissions(Some(field), None, cx);
            }
        }

        pub(super) fn mac_repair(&mut self, target: Repair, cx: &mut Context<Self>) {
            self.guide.access.repair = None;
            if self.busy() || self.asr.is_some() || self.mac_outside_applications() {
                cx.notify();
                return;
            }
            self.read_permissions(Some(target.field()), Some(target), cx);
        }

        fn read_permissions(
            &mut self,
            field: Option<Field>,
            repair: Option<Repair>,
            cx: &mut Context<Self>,
        ) {
            if !self.mac_permissions_enabled()
                || self.access_disabled()
                || !self.access_visible()
                || self.guide.pending()
            {
                return;
            }
            let check_keys = !self.shortcuts_reserved()
                && self.profile.library.settings()["listen"] == true
                && (field == Some(Field::Keys)
                    || field.is_none()
                        && !self.shortcut_ready()
                        && (self.in_access_settings() || self.guide.step == Step::Keys));
            if field == Some(Field::Keys) && !check_keys {
                return;
            }
            let serial = self.guide.serial;
            let prompts = self.guide.access.prompted;
            self.guide.access.requesting = true;
            let task = cx.background_spawn(async move {
                query_permissions(field, check_keys, prompts, repair)
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let retry = this.update(cx, |app, cx| {
                    if app.guide.serial != serial {
                        return false;
                    }
                    app.guide.access.requesting = false;
                    cx.notify();
                    if !app.access_visible() {
                        return false;
                    }
                    let outcome = match result {
                        Err(e) => {
                            if field.is_some() {
                                app.error = Some(e.to_string());
                            }
                            return false;
                        }
                        Ok(outcome) => outcome,
                    };
                    app.guide.access.prompted = outcome.prompts;
                    if let Some(state) = outcome.audio {
                        let granted = state.mic == "granted";
                        app.guide.access.granted = [granted, state.system];
                        // A previous level test cannot establish access after
                        // permission was revoked in System Settings.
                        if !granted {
                            app.guide.mic = Signal::Idle;
                        }
                        if !state.system {
                            app.guide.system = Signal::Idle;
                        }
                        app.guide.access.mac_audio = Some(state);
                        if granted
                            && matches!(app.phase, Phase::Guide(_))
                            && app.guide.step == Step::MicAccess
                        {
                            let next = app.guide.complete_microphone_permission();
                            app.open_step(next, cx);
                        }
                    }
                    if check_keys {
                        app.guide.access.keys = outcome.keys;
                        app.guide.access.keys_granted = outcome.keys.is_none();
                        if outcome.keys.is_none() && !app.shortcut_ready() {
                            app.retry_shortcut_listener(cx);
                        }
                    }
                    if let Action::Pane(url) = outcome.action {
                        cx.open_url(url);
                    }
                    outcome.action == Action::Request
                })?;
                if retry {
                    cx.background_executor()
                        .timer(Duration::from_millis(650))
                        .await;
                    this.update(cx, |app, cx| {
                        if app.guide.serial == serial {
                            app.refresh_access_on_focus(cx);
                        }
                    })?;
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
            cx.notify();
        }
    }

    fn launch_after_exit(app: PathBuf) -> anyhow::Result<()> {
        // Wait for the current process to release its profile before Launch Services
        // opens the new copy. The path is passed as a positional argument.
        Command::new("/bin/sh").args([
            "-c",
            "for _ in $(seq 100); do if ! kill -0 \"$1\" 2>/dev/null; then exec /usr/bin/open -n -a \"$2\"; fi; sleep .1; done",
            "resona-reopen",
            &std::process::id().to_string(),
        ]).arg(app).spawn()?;
        Ok(())
    }
}
