//! Startup can suggest a newer version. Only a manual check can authorize a download.
mod cache;
mod feed;
#[cfg(any(
    test,
    all(
        target_os = "macos",
        any(feature = "installed", feature = "test-channel")
    )
))]
pub(crate) mod mac;
mod panel;
#[cfg(any(
    test,
    all(windows, feature = "installed", not(feature = "test-channel"))
))]
mod payload;
mod release;
#[cfg(all(windows, feature = "installed", not(feature = "test-channel")))]
pub(crate) mod stable;
#[cfg(not(feature = "test-channel"))]
mod startup;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use tests::{exercise, exercise_version};
mod transfer;

use crate::{Phase, Resona};
pub(crate) use cache::regular;
use cache::{Cache, Entry};
use feed::Github;
use gpui::prelude::*;
use gpui::{App, Context, Window, WindowId};
use release::Platform;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
use transfer::Offer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Issue {
    Network,
    Access,
    Package,
    Checksum,
    Disk,
    #[cfg(windows)]
    InstallerCancelled,
    #[cfg(windows)]
    InstallerFailed,
    Cancelled,
}

impl From<std::io::Error> for Issue {
    fn from(_: std::io::Error) -> Self {
        Self::Disk
    }
}
type Result<T> = std::result::Result<T, Issue>;

struct Job {
    cancel: AtomicBool,
    percent: AtomicU8,
    deadline: Instant,
}
impl Job {
    fn new(seconds: u64) -> Self {
        Self {
            cancel: AtomicBool::new(false),
            percent: AtomicU8::new(0),
            deadline: Instant::now() + Duration::from_secs(seconds),
        }
    }
    fn remaining(&self) -> Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .ok_or(Issue::Network)
    }
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Issue::Cancelled);
        }
        self.remaining().map(|_| ())
    }
    fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Restore,
    Check,
    Download,
    Open(WindowId),
    #[cfg(windows)]
    Reveal(WindowId),
}

#[derive(Default)]
pub(crate) struct Updates {
    running: Option<(Action, Arc<Job>)>,
    latest: Option<semver::Version>,
    offer: Option<Offer>,
    issue: Option<Issue>,
    forget: bool,
    queued_check: bool,
    restart: bool,
    #[cfg(feature = "test-channel")]
    access: bool,
}
impl Drop for Updates {
    fn drop(&mut self) {
        if let Some((_, job)) = &self.running {
            job.cancel();
        }
    }
}
impl Updates {
    pub(crate) fn newer_version(&self) -> Option<&semver::Version> {
        static INSTALLED: std::sync::LazyLock<semver::Version> = std::sync::LazyLock::new(|| {
            semver::Version::parse(crate::profile::VERSION).expect("package version")
        });
        self.latest.as_ref().filter(|v| **v > *INSTALLED)
    }

    pub(crate) fn busy(&self) -> bool {
        self.running.is_some()
    }
    fn cancel(&self) {
        if let Some((Action::Check | Action::Download, job)) = &self.running {
            job.cancel();
        }
    }
    fn failed(&mut self, issue: Issue) {
        if issue == Issue::Access || !matches!(self.offer, Some(Offer::Available(..))) {
            self.offer = None;
        }
        self.issue = (issue != Issue::Cancelled).then_some(issue);
        #[cfg(feature = "test-channel")]
        {
            self.access = issue == Issue::Access;
        }
    }
    #[cfg(feature = "test-channel")]
    pub(crate) fn access_visible(&self) -> bool {
        self.access
    }
}

pub(crate) fn clear_cache(profile: &std::path::Path) -> anyhow::Result<()> {
    Cache::new(profile, Platform::current())
        .clear()
        .map_err(|_| anyhow::anyhow!("Could not clear the update cache"))
}

impl Resona {
    pub(crate) fn restore_updates(&mut self, cx: &mut Context<Self>) {
        if !cfg!(test) && self.updates.offer.is_none() {
            self.update_action(Action::Restore, cx);
            #[cfg(not(feature = "test-channel"))]
            if cfg!(feature = "installed") && !self.profile.explicit_profile {
                static START: std::sync::Once = std::sync::Once::new();
                START.call_once(|| self.check_on_launch(cx));
            }
        }
    }
    fn update_window(&self, win: &Window) -> bool {
        let window = win.window_handle();
        if !self.windows.owns_library(window.window_id()) || win.root::<Self>().flatten().is_none()
        {
            return false;
        }
        self.phase == Phase::Library && matches!(self.help, crate::help::Help::Updates) && {
            #[cfg(feature = "test-channel")]
            {
                self.test_tools.is_library(window.window_id())
            }
            #[cfg(not(feature = "test-channel"))]
            {
                let _ = window;
                true
            }
        }
    }
    pub(crate) fn check_updates(&mut self, win: &Window, cx: &mut Context<Self>) {
        if !self.update_window(win) {
            return;
        }
        if matches!(self.updates.running, Some((Action::Restore, _))) {
            self.updates.queued_check = true;
        } else if !cfg!(test)
            && !matches!(
                self.updates.offer,
                Some(Offer::Ready(_) | Offer::Available(..))
            )
        {
            self.update_action(Action::Check, cx);
        }
    }
    pub(crate) fn forget_updates(&mut self, cx: &mut Context<Self>) {
        self.updates.queued_check = false;
        #[cfg(feature = "test-channel")]
        {
            if self.updates.access {
                self.clear_draft_token(cx);
            }
            self.updates.access = false;
        }
        if matches!(
            self.updates.running,
            Some((Action::Check | Action::Download, _))
        ) {
            self.updates.forget = true;
            self.updates.cancel();
        } else if !matches!(self.updates.offer, Some(Offer::Ready(_))) {
            self.updates.issue = None;
            self.updates.offer = None;
        }
        cx.notify();
    }
    fn update_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.updates.busy()
            || (action != Action::Restore
                && (self.phase != Phase::Library
                    || !matches!(self.help, crate::help::Help::Updates)))
        {
            return;
        }
        let cache = Cache::new(self.profile.path(), Platform::current());
        let job = Arc::new(Job::new(match action {
            Action::Restore => 60,
            Action::Check => 20,
            _ => 900,
        }));
        let worker = job.clone();
        let task = match action {
            Action::Restore => cx.background_spawn(async move {
                cache
                    .restore(&worker)
                    .map(|result| result.map(Offer::Ready))
            }),
            Action::Check => {
                self.updates.offer = None;
                let feed = Github::from_profile(&self.profile);
                cx.background_spawn(async move { cache.check(&mut feed?, &worker).map(Some) })
            }
            Action::Download => {
                let Some(Offer::Available(release, checked_at)) = &self.updates.offer else {
                    return;
                };
                if release.asset.is_none() {
                    return;
                }
                let (release, when) = (release.clone(), *checked_at);
                let feed = Github::from_profile(&self.profile);
                cx.background_spawn(async move {
                    cache
                        .download(release, when, &mut feed?, &worker)
                        .map(|e| Some(Offer::Ready(e)))
                })
            }
            #[cfg(windows)]
            Action::Reveal(_) => self.verify_download(&job, cx),
            Action::Open(_) => self.verify_download(&job, cx),
        };
        #[cfg(feature = "test-channel")]
        {
            if self.updates.access {
                self.clear_draft_token(cx);
            }
            self.updates.access = false;
        }
        self.updates.issue = None;
        self.updates.forget = false;
        self.updates.running = Some((action, job.clone()));
        #[cfg(all(
            target_os = "macos",
            any(feature = "installed", feature = "test-channel"),
            not(test)
        ))]
        let task = {
            let installed = !self.profile.explicit_profile;
            cx.background_spawn(async move {
                let result = task.await;
                let ready = matches!(&result, Ok(Some(Offer::Ready(entry))) if entry.platform == Platform::Dmg);
                let restart = installed && ready && !matches!(action, Action::Open(_)) && mac::eligible();
                (result, restart)
            })
        };
        #[cfg(not(all(
            target_os = "macos",
            any(feature = "installed", feature = "test-channel"),
            not(test)
        )))]
        let task = async move { (task.await, false) };
        cx.spawn(async move |this, cx| {
            let (result, restart) = task.await;
            this.update(cx, |app, cx| {
                app.updates.running = None;
                if app.updates.forget {
                    app.updates.offer = None;
                    app.updates.issue = None;
                    app.updates.forget = false;
                } else {
                    match result {
                        Ok(offer) => {
                            if !release::TEST && action == Action::Check {
                                app.updates.latest = offer.as_ref().map(|offer| match offer {
                                    Offer::Available(r, _) | Offer::Current(r) => r.version.clone(),
                                    Offer::Ready(e) => e.release.version.clone(),
                                });
                            }
                            app.updates.offer = offer;
                            match action {
                                Action::Open(id) => app.open_verified_package(id, cx),
                                #[cfg(windows)]
                                Action::Reveal(id) => {
                                    if app.phase == Phase::Library
                                        && matches!(app.help, crate::help::Help::Updates)
                                        && app.windows.owns_library(id)
                                        && library_focused(id, cx)
                                        && let Some(Offer::Ready(entry)) = &app.updates.offer
                                    {
                                        cx.reveal_path(&entry.file());
                                    }
                                }
                                _ => app.updates.restart = restart,
                            }
                        }
                        Err(_) if action == Action::Restore => (),
                        Err(issue) => app.updates.failed(if job.cancel.load(Ordering::Acquire) {
                            Issue::Cancelled
                        } else {
                            issue
                        }),
                    }
                }
                if std::mem::take(&mut app.updates.queued_check) && app.updates.offer.is_none() {
                    app.update_action(Action::Check, cx);
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        if action == Action::Download {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    if !this.update(cx, |app, cx| {
                        let running = matches!(app.updates.running, Some((Action::Download, _)));
                        if running {
                            cx.notify();
                        }
                        running
                    })? {
                        break;
                    }
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        }
        cx.notify();
    }
    fn verify_download(
        &self,
        job: &Arc<Job>,
        cx: &Context<Self>,
    ) -> gpui::Task<Result<Option<Offer>>> {
        let entry = match &self.updates.offer {
            Some(Offer::Ready(entry)) => entry.clone(),
            _ => return gpui::Task::ready(Err(Issue::Package)),
        };
        let worker = job.clone();
        cx.background_spawn(async move {
            verify_for_open(entry, &worker).map(|e| Some(Offer::Ready(e)))
        })
    }

    fn verify_update(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if win.is_window_active() && self.update_window(win) {
            self.update_action(Action::Open(win.window_handle().window_id()), cx);
        }
    }
    fn ready_to_open(&mut self, id: WindowId, cx: &mut Context<Self>) -> bool {
        if cfg!(test) {
            return false;
        }
        if self.phase != Phase::Library
            || !matches!(self.help, crate::help::Help::Updates)
            || !self.windows.owns_library(id)
            || !library_focused(id, cx)
        {
            self.error = Some(
                self.lang
                    .t("Вернитесь в Resona.", "Return to Resona.")
                    .into(),
            );
            return false;
        }
        if self.busy()
            || self.asr.is_some()
            || self.archive.busy()
            || self.storage.busy()
            || self.analysis_busy()
            || self.chat.busy()
            || self.schedule.busy()
            || self.calendar.summary_busy()
            || self.models.progress().is_some()
        {
            self.error = Some(
                self.lang
                    .t(
                        "Дождитесь окончания записи и обработки.",
                        "Wait for recording and processing to finish.",
                    )
                    .into(),
            );
            return false;
        }
        self.can_close(cx)
    }
    fn open_verified_package(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if !self.ready_to_open(id, cx) {
            return;
        }
        if let Some(Offer::Ready(entry)) = &self.updates.offer {
            #[cfg(all(
                target_os = "macos",
                any(feature = "installed", feature = "test-channel"),
                not(test)
            ))]
            if self.updates.restart
                && !self.profile.explicit_profile
                && entry.platform == Platform::Dmg
            {
                self.prepare_restart(entry.clone(), id, cx);
                return;
            }
            #[cfg(windows)]
            if entry.platform == Platform::Exe {
                let started = std::env::current_exe().and_then(|exe| {
                    let dir = Platform::installation(&exe).ok_or(std::io::ErrorKind::NotFound)?;
                    resona_platform::start_update_installer(&entry.file(), dir)
                });
                match started {
                    Ok(()) => cx.quit(),
                    Err(error) => {
                        // Keep the verified package and show the result in
                        // the dialog itself, even after a notification expires.
                        self.updates.issue =
                            Some(if error.kind() == std::io::ErrorKind::Interrupted {
                                Issue::InstallerCancelled
                            } else {
                                Issue::InstallerFailed
                            });
                    }
                }
                return;
            }
            // On Windows GPUI only queues the shell operation. Exiting here
            // can cancel it before Explorer opens the portable archive.
            cx.open_with_system(&entry.file());
            #[cfg(not(windows))]
            cx.quit();
        }
    }

    #[cfg(all(
        target_os = "macos",
        any(feature = "installed", feature = "test-channel"),
        not(test)
    ))]
    fn prepare_restart(&mut self, entry: Entry, id: WindowId, cx: &mut Context<Self>) {
        let job = Arc::new(Job::new(900));
        self.updates.running = Some((Action::Open(id), job.clone()));
        let worker = job.clone();
        let task = cx.background_spawn(async move { mac::prepare(&entry, &worker) });
        cx.spawn(async move |this, cx| {
            let prepared = task.await;
            this.update(cx, |app, cx| {
                app.updates.running = None;
                if app.ready_to_open(id, cx) {
                    if job.check().is_ok() && prepared.is_ok_and(|ready| ready.commit().is_ok()) {
                        cx.quit();
                        return;
                    }
                    app.updates.restart = false;
                    app.error = Some(app.lang.t(
                        "Не удалось подготовить перезапуск. Откройте образ для ручной установки.",
                        "Could not prepare the restart. Open the disk image to install manually.",
                    ).into());
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }
}

fn library_focused(id: WindowId, cx: &App) -> bool {
    cx.active_window().is_some_and(|win| win.window_id() == id)
}

fn verify_for_open(entry: Entry, job: &Job) -> Result<Entry> {
    if let Err(issue) = transfer::verify(&entry, job) {
        if issue == Issue::Checksum {
            let _ = entry.remove();
        }
        return Err(issue);
    }
    Ok(entry)
}
