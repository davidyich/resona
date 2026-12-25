mod controls;
mod guide;
mod service;
#[cfg(test)]
mod tests;

use crate::{
    Language, Phase, Profile, Resona,
    editor::{Editor, EditorEvent},
};
use gpui::{App, Context, Entity, FocusHandle, Focusable, Window, prelude::*};
use resona_library::{
    Error, Result,
    sync::{Mode, Report, SyncSnapshot},
};
use serde_json::{Value, json};
use service::{Connection, Outcome, explain};
use std::sync::Arc;
use std::time::{Duration, Instant};

const INTERVALS: [u64; 5] = [0, 2, 5, 10, 1440];
fn strval(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn connected(p: &Value) -> bool {
    !strval(&p["repo"]).trim().is_empty() && !strval(&p["keys"]["token"]).trim().is_empty()
}
fn interval(p: &Value) -> u64 {
    if !connected(p) {
        return 2;
    }
    if p["autoSync"] != true {
        return 0;
    }
    p["syncMinutes"]
        .as_u64()
        .filter(|n| INTERVALS[1..].contains(n))
        .unwrap_or(2)
}
fn due(p: &Value, last_attempt: Option<Instant>, now: Instant) -> bool {
    let minutes = interval(p);
    connected(p)
        && minutes > 0
        && last_attempt.is_none_or(|last| {
            now.saturating_duration_since(last) >= Duration::from_secs(minutes * 60)
        })
}

struct Draft {
    cloud: bool,
    existing: bool,
    repo: Entity<Editor>,
    endpoint: Entity<Editor>,
    token: Entity<Editor>,
    password: Entity<Editor>,
    generated: Option<String>,
    reuse_local: bool,
    encrypted: bool,
    audio: bool,
    interval: u64,
}

pub struct Archive {
    draft: Draft,
    labels: Option<(Language, bool, bool)>,
    picker: Option<controls::Picker>,
    cursor: crate::picker::Cursor,
    active: Option<Arc<()>>,
    last_attempt: Option<Instant>,
    message: Option<String>,
    failed: bool,
    disconnecting: bool,
    disconnect_button: FocusHandle,
    cancel_disconnect: FocusHandle,
    guide: guide::Guide,
    last_sync: Option<(String, Report)>,
}

fn field(
    text: &str,
    placeholder: &'static str,
    secret: bool,
    cx: &mut Context<Resona>,
) -> Entity<Editor> {
    let field = cx.new(|cx| {
        let editor = Editor::new(text.to_owned(), placeholder.into(), false, cx).label(placeholder);
        if secret { editor.sensitive() } else { editor }
    });
    cx.subscribe(&field, |app, _, event, cx| {
        if matches!(event, EditorEvent::Change) && !app.archive.busy() {
            app.archive.message = None;
            app.archive.failed = false;
            cx.notify()
        }
    })
    .detach();
    field
}
impl Archive {
    pub fn new(profile: &Profile, cx: &mut Context<Resona>) -> Self {
        let l = profile.lang;
        let p = profile.library.settings();
        let linked = connected(p);
        let imported = !linked && strval(&p["repo"]).is_empty() && p["importedArchive"].is_object();
        let fields = if imported { &p["importedArchive"] } else { p };
        let cloud = fields["syncProvider"] == "cloudflare";
        let draft = Draft {
            cloud,
            // Opening the form should never prepare an empty archive for publication.
            existing: true,
            repo: field(
                strval(&fields["repo"]),
                if cloud {
                    l.t("ID библиотеки", "Library ID")
                } else {
                    "owner/repo"
                },
                false,
                cx,
            ),
            endpoint: field(
                strval(&fields["syncEndpoint"]),
                l.t("Адрес Worker", "Worker endpoint"),
                false,
                cx,
            ),
            token: field(
                "",
                if linked {
                    l.t("Сохранён · введите для замены", "Saved · type to replace")
                } else {
                    l.t("Вставьте токен", "Paste token")
                },
                true,
                cx,
            ),
            password: field(
                "",
                l.t(
                    "Вставьте пароль с первого устройства",
                    "Paste the password from your first device",
                ),
                true,
                cx,
            ),
            generated: None,
            reuse_local: imported && profile.library.encrypted() && fields["reuseLocal"] == true,
            encrypted: fields["encrypted"] != false,
            audio: fields["audio"] == true,
            interval: if imported {
                fields["syncMinutes"]
                    .as_u64()
                    .filter(|v| INTERVALS.contains(v))
                    .unwrap_or(0)
            } else {
                interval(p)
            },
        };
        Self {
            draft,
            labels: None,
            picker: None,
            cursor: Default::default(),
            active: None,
            last_attempt: None,
            message: None,
            failed: false,
            disconnecting: false,
            disconnect_button: cx.focus_handle().tab_index(0).tab_stop(true),
            cancel_disconnect: cx.focus_handle().tab_index(0).tab_stop(true),
            guide: guide::Guide::new(cx),
            last_sync: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }
    pub(crate) fn draft_password(&self) -> Option<&str> {
        if self.draft.existing || !self.draft.encrypted {
            return None;
        }
        self.draft.generated.as_deref()
    }
    pub(crate) fn clear_password(&mut self) {
        self.draft.generated = None;
    }
    fn changed(&self, p: &Value, cx: &App) -> bool {
        let d = &self.draft;
        !d.token.read(cx).value().trim().is_empty()
            || d.audio != (p["audio"] == true)
            || d.interval != interval(p)
    }
    fn error(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
        self.failed = true;
        self.active = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Test,
    Apply,
    Manual,
    Auto,
}

impl Resona {
    pub fn start_archive(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                if this
                    .update(cx, |app, cx| {
                        if !app.can_sync() || app.archive.busy() {
                            return;
                        }
                        let p = app.profile.library.settings();
                        if p["autoSync"] == true && due(p, app.archive.last_attempt, Instant::now())
                        {
                            app.submit_sync(Action::Auto, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach()
    }
    fn can_sync(&self) -> bool {
        let lib = &self.profile.library;
        self.phase == Phase::Library
            && !self.erase.busy()
            && lib.settings()["onboarded"] == true
            && !self.profile.using_original()
            && !lib.is_preview()
            && lib.is_writable()
    }

    pub fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.submit_sync(Action::Manual, cx)
    }
    fn submit_sync(&mut self, action: Action, cx: &mut Context<Self>) {
        self.submit_sync_with(action, cx, Connection::run)
    }

    fn submit_sync_with(
        &mut self,
        action: Action,
        cx: &mut Context<Self>,
        transfer: impl FnOnce(&Connection, Option<SyncSnapshot>, std::sync::Weak<()>) -> Result<Outcome>
        + Send
        + 'static,
    ) {
        if !self.can_sync() || self.archive.busy() {
            return;
        }
        if action != Action::Test
            && ((action == Action::Apply && self.busy())
                || self.imports_busy()
                || self.media.speech.busy()
                || self.asr.is_some()
                || self.analysis_busy()
                || self.calendar.summary_busy()
                || self.schedule.busy())
        {
            if action != Action::Auto {
                let message = if action == Action::Apply && self.recording_state().is_some() {
                    self.lang.t(
                        "Завершите запись, чтобы изменить подключение.",
                        "Finish recording before changing the connection.",
                    )
                } else {
                    self.lang.t(
                        "Дождитесь окончания обработки.",
                        "Wait for processing to finish.",
                    )
                };
                self.notify_user(message, cx);
            }
            return;
        }
        let lib = &self.profile.library;
        let configuration = match action {
            Action::Test | Action::Apply => Connection::draft(&self.archive.draft, lib, cx),
            _ => Connection::saved(lib.settings()),
        };
        if action != Action::Test {
            self.archive.last_attempt = Some(Instant::now())
        }
        let (connection, snapshot) = match configuration.and_then(|options| {
            let snapshot = if action == Action::Test {
                None
            } else {
                Some(SyncSnapshot::capture(lib)?)
            };
            Ok((options, snapshot))
        }) {
            Ok(input) => input,
            Err(error) => {
                self.archive
                    .error(explain(error, self.lang, self.archive.draft.cloud));
                cx.notify();
                return;
            }
        };
        let cloud = connection.cloud;
        let lifetime = Arc::downgrade(self.archive.active.insert(Arc::new(())));
        self.archive.failed = false;
        self.archive.message = Some(
            if cloud {
                self.lang.t(
                    "Подключаемся к Cloudflare Worker",
                    "Connecting to Cloudflare Worker",
                )
            } else {
                self.lang.t("Подключаемся к GitHub", "Connecting to GitHub")
            }
            .into(),
        );
        let worker = lifetime.clone();
        let task = cx.background_spawn(async move {
            let result = transfer(&connection, snapshot, worker);
            (connection, result)
        });
        cx.spawn(async move |this, cx| {
            let (connection, result) = task.await;
            let finish = match result {
                Err(error) => Err(error),
                Ok(Outcome::Probe(existing)) => Ok(Completion::Probe(existing)),
                Ok(Outcome::Transfer(mut pending)) => loop {
                    let step = this.update(cx, |app, cx| {
                        if !app.can_sync() || lifetime.strong_count() == 0 {
                            return Err(Error::Changed);
                        }
                        let result = pending.advance(&mut app.profile.library);
                        cx.notify();
                        result
                    })?;
                    match step {
                        Ok(Some(report)) => break Ok(Completion::Synced(report)),
                        Err(error) => break Err(error),
                        Ok(None) => {
                            cx.background_executor()
                                .timer(Duration::from_millis(1))
                                .await
                        }
                    }
                },
            };
            this.update(cx, |app, cx| {
                if lifetime.strong_count() == 0 {
                    return;
                }
                app.archive.active = None;
                if let Err(error) =
                    finish.and_then(|done| app.finish_sync(done, action, &connection, cx))
                {
                    app.archive.error(explain(error, app.lang, cloud))
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn finish_sync(
        &mut self,
        done: Completion,
        action: Action,
        connection: &Connection,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let l = self.lang;
        match done {
            Completion::Probe(existing) => {
                if !connected(self.profile.library.settings())
                    && existing != self.archive.draft.existing
                {
                    self.archive.error(if existing {
                        l.t(
                            "Здесь уже есть архив Resona. Выберите «Существующий архив».",
                            "A Resona archive already exists here. Choose Existing archive.",
                        )
                    } else {
                        l.t(
                            "Архив Resona не найден. Проверьте адрес или выберите «Новый архив».",
                            "No Resona archive found. Check the address or choose New archive.",
                        )
                    });
                    return Ok(());
                }
                let status = if !existing {
                    l.t(
                        "Архив Resona ещё не создан.",
                        "The Resona archive has not been created yet.",
                    )
                } else if connection.encrypted {
                    l.t("Пароль Resona подошёл.", "The Resona password is correct.")
                } else {
                    l.t(
                        "Архив читается в открытом режиме.",
                        "The unencrypted archive is readable.",
                    )
                };
                let permissions = if connection.cloud {
                    l.t(
                        "Cloudflare Worker доступен.",
                        "Cloudflare Worker is available.",
                    )
                } else {
                    l.t("Приватный репозиторий доступен. Для синхронизации нужен доступ Contents на чтение и запись.","Private repository available. Sync requires read and write access to Contents.")
                };
                self.archive.message = Some(format!("{status} {permissions}"));
            }
            Completion::Synced(report) => {
                if action == Action::Apply {
                    self.profile.library.update_settings(connection.patch())?;
                    let started = self.archive.last_attempt;
                    self.archive = Archive::new(&self.profile, cx);
                    self.archive.last_attempt = started;
                }
                let new_lang = match self.profile.library.settings()["uiLanguage"].as_str() {
                    Some("ru") => Language::Ru,
                    Some("en") => Language::En,
                    _ => l,
                };
                if new_lang != l {
                    self.profile
                        .initialize(json!({}), new_lang)
                        .map_err(|_| Error::Inconsistent)?;
                    self.lang = new_lang;
                }
                let time = jiff::Zoned::now().strftime("%H:%M").to_string();
                self.archive.message = Some(format!(
                    "{} {} · {} {} · {}",
                    self.lang.t("Получено", "Received"),
                    report.pulled,
                    self.lang.t("отправлено", "sent"),
                    report.pushed,
                    time
                ));
                self.archive.last_sync = Some((time, report));
            }
        }
        Ok(())
    }

    fn disconnect_archive(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.archive.busy() || !self.can_sync() || !self.archive.disconnecting {
            return;
        }
        let result=self.profile.library.update_settings(json!({"repo":"","syncEndpoint":"","importedArchive":null,"autoSync":false,"audio":false,"encrypted":true,"keys":{"token":"","passphrase":""}}));
        match result {
            Ok(()) => {
                self.archive = Archive::new(&self.profile, cx);
                self.archive
                    .draft
                    .repo
                    .read(cx)
                    .focus_handle(cx)
                    .focus(win, cx);
            }
            Err(error) => self
                .archive
                .error(explain(error, self.lang, self.archive.draft.cloud)),
        }
        cx.notify();
    }
}

enum Completion {
    Probe(bool),
    Synced(Report),
}
