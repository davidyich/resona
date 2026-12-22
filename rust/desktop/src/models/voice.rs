use super::{ModelId, ModelInfo, name};
use crate::{
    Language, Page, Resona,
    picker::{Cursor, Intent},
    settings::Tab,
    speech::{Job, model_choices, model_rating, probe::Probe, selected},
    style::icon,
};
use gpui::{prelude::*, *};
use resona_audio::Kind;
use serde_json::{Value, json};
use std::{cell::OnceCell, sync::Arc};
mod controls;
#[cfg(all(windows, target_arch = "x86_64"))]
mod cuda;
#[cfg(all(test, windows))]
mod render_test;
mod transfer;

#[derive(Default)]
pub(super) struct Panel {
    draft: Value,
    #[cfg(all(windows, target_arch = "x86_64"))]
    cuda: cuda::Pack,
    menu: Option<Menu>,
    menu_triggers: [OnceCell<FocusHandle>; 6],
    menu_cursor: Cursor,
    confirm: Option<Change>,
    probe: Option<(ModelId, Arc<Job>)>,
    report: Option<(ModelId, bool, String)>,
    pub(super) removing: Option<ModelId>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some((_, job)) = &self.probe {
            job.stop();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Language,
    Dictation,
    Meeting,
    Insertion,
    Cloud,
    Reminder,
}

impl Panel {
    fn menu_trigger(&self, menu: Menu, cx: &App) -> &FocusHandle {
        self.menu_triggers[menu as usize].get_or_init(|| cx.focus_handle().tab_stop(true))
    }

    fn open_menu(&mut self, kind: Menu) {
        self.menu_cursor
            .scroll
            .scroll_to_item(self.menu_cursor.index);
        self.confirm = None;
        self.menu = Some(kind);
    }

    fn close_menu(&mut self, win: &mut Window, cx: &mut App) -> bool {
        let Some(menu) = self.menu.take() else {
            return false;
        };
        self.menu_trigger(menu, cx).focus(win, cx);
        true
    }
}

#[derive(Clone, Copy)]
enum Change {
    #[cfg(all(windows, target_arch = "x86_64"))]
    Cuda,
    Download(Kind, ModelId),
    Remove(ModelInfo),
}

fn language_patch(prefs: &Value, language: &str, ui: &str, inventory: &[ModelInfo]) -> Value {
    let mut patch = json!({"language":language});
    for (kind, key) in [(Kind::Dictation, "dictation"), (Kind::Meeting, "meeting")] {
        let current = selected(prefs, kind);
        let id = if current == ModelId::Gigaam && language == "en" {
            if kind == Kind::Dictation {
                ModelId::Parakeet
            } else {
                model_choices(&patch, kind)
                    .into_iter()
                    .find(|&id| inventory.iter().any(|m| m.id == id && m.installed))
                    .unwrap_or(ModelId::WhisperTurbo)
            }
        } else {
            current.for_language(
                kind,
                prefs[format!("{key}Chosen")] == true,
                language,
                ui,
                inventory,
            )
        };
        if id != current {
            patch[key] = id.as_str().into();
        }
    }
    patch
}

impl Resona {
    pub(crate) fn staged_meeting_keys(&self) -> Option<&Value> {
        self.models.panel.draft.get("meetingKeys")
    }

    pub(crate) fn stage_meeting_keys(&mut self, keys: Value, cx: &mut Context<Self>) {
        self.stage_voice(json!({"meetingKeys":keys}), cx);
    }

    pub(crate) fn voice_mic_id(&self) -> &str {
        self.voice_value("micId").as_str().unwrap_or_default()
    }

    pub(crate) fn stage_voice_mic(&mut self, id: &str, cx: &mut Context<Self>) {
        self.stage_voice(json!({"micId":id}), cx);
    }

    fn voice_value(&self, key: &str) -> &Value {
        self.models
            .panel
            .draft
            .get(key)
            .unwrap_or_else(|| &self.profile.library.settings()[key])
    }

    fn voice_values(&self) -> Value {
        let mut prefs = json!({});
        for key in [
            "language",
            "uiLanguage",
            "meeting",
            "dictation",
            "meetingChosen",
            "dictationChosen",
            "dictationInsertion",
            "cloudModel",
            "quietMinutes",
        ] {
            prefs[key] = self.voice_value(key).clone();
        }
        prefs
    }

    fn stage_voice(&mut self, changes: Value, cx: &mut Context<Self>) {
        let Value::Object(changes) = changes else {
            return;
        };
        let saved = self.profile.library.settings();
        let panel = &mut self.models.panel;
        if let Some((ModelId::Openai, job)) = &panel.probe {
            job.stop();
        }
        panel.report = None;
        for (key, value) in changes {
            if saved[&key] == value || key == "micId" && saved[&key].is_null() && value == "" {
                if let Some(fields) = panel.draft.as_object_mut() {
                    fields.remove(&key);
                }
            } else {
                panel.draft[key] = value;
            }
        }
        cx.notify();
    }

    pub(crate) fn voice_dirty(&self) -> bool {
        self.models
            .panel
            .draft
            .as_object()
            .is_some_and(|fields| !fields.is_empty())
    }

    pub(crate) fn voice_patch(&self, cx: &App) -> Result<Value, &'static str> {
        let prefs = self.profile.library.settings();
        if self.voice_value("meeting") == "openai" {
            let key = self.provider_key("openai", cx);
            if key.is_empty()
                && prefs["keys"]["openai"]
                    .as_str()
                    .is_some_and(|key| !key.trim().is_empty())
            {
                return Err(self.lang.t(
                    "Добавьте ключ OpenAI для расшифровки.",
                    "Add your OpenAI key to transcribe.",
                ));
            }
            if key.len() > 8192 || !key.bytes().all(|c| c.is_ascii_graphic()) {
                return Err(self
                    .lang
                    .t("Проверьте ключ OpenAI.", "Check the OpenAI API key."));
            }
        }
        Ok(if self.voice_dirty() {
            self.models.panel.draft.clone()
        } else {
            json!({})
        })
    }

    pub(crate) fn voice_saved(&mut self, cx: &mut Context<Self>) {
        if self.models.panel.draft.get("quietMinutes").is_some() {
            self.update_reminder_minutes();
        }
        self.models.panel.draft = Value::Null;
        self.models.panel.report = None;
        cx.notify();
    }

    fn reset_voice_draft(&mut self) {
        self.models.panel.draft = Value::Null;
        // The download can finish in the catalog, but its old picker must
        // never reapply a discarded choice to a later settings session.
        for active in &mut self.models.loading {
            active.choose.clear();
        }
    }

    pub(crate) fn discard_voice_changes(&mut self, cx: &mut Context<Self>) {
        self.reset_voice_draft();
        let panel = &mut self.models.panel;
        panel.menu = None;
        panel.confirm = None;
        panel.report = None;
        if let Some((_, job)) = &panel.probe {
            job.stop();
        }
        self.end_key_capture(cx);
        self.cleanup_saved(cx);
        cx.notify();
    }

    pub(crate) fn refresh_voice(&mut self, _cx: &mut Context<Self>) {
        let close = self.page != Page::Settings || self.settings_tab != Tab::Voice;
        if self.page != Page::Settings {
            self.reset_voice_draft();
        }
        let cloud = self.voice_value("meeting") == "openai";
        let panel = &mut self.models.panel;
        if close {
            panel.menu = None;
            panel.confirm = None;
        }
        if (close || !cloud)
            && let Some((ModelId::Openai, job)) = &panel.probe
        {
            job.stop();
        }
    }

    pub(super) fn set_voice_model(&mut self, id: ModelId, kind: Kind, cx: &mut Context<Self>) {
        let key = if kind == Kind::Dictation {
            "dictation"
        } else {
            "meeting"
        };
        if !id.supports(kind) || id == ModelId::Gigaam {
            return;
        }
        self.stage_voice(json!({(key):id.as_str(),(format!("{key}Chosen")):true}), cx);
    }

    fn voice_menu_key(
        &mut self,
        kind: Menu,
        items: &[(&'static str, &'static str)],
        selected: Option<usize>,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.models.panel;
        let open = panel.menu == Some(kind);
        let labels: Vec<_> = items.iter().map(|item| item.1).collect();
        let initial = selected.unwrap_or_else(|| {
            if matches!(event.keystroke.key.as_str(), "up" | "end") {
                items.len().saturating_sub(1)
            } else {
                0
            }
        });
        match panel.menu_cursor.key(event, &labels, initial, open) {
            Intent::Preview => panel.open_menu(kind),
            Intent::Choose(index) => {
                panel.close_menu(win, cx);
                if let Some(&(value, _)) = items.get(index) {
                    self.voice_choose(kind, value, cx);
                }
            }
            Intent::Close => {
                panel.close_menu(win, cx);
            }
            Intent::Tab => {
                panel.close_menu(win, cx);
                cx.notify();
                return;
            }
            Intent::Ignore => return,
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn voice_choose(&mut self, menu: Menu, value: &'static str, cx: &mut Context<Self>) {
        self.models.panel.menu = None;
        self.models.panel.confirm = None;
        self.models.panel.report = None;
        let prefs = self.voice_values();
        let patch = match menu {
            Menu::Language => {
                language_patch(&prefs, value, self.lang.code(), self.models.available())
            }
            Menu::Insertion => json!({"dictationInsertion":value}),
            Menu::Cloud => json!({"cloudModel":value}),
            Menu::Reminder => json!({"quietMinutes":value.parse::<u32>().unwrap_or_default()}),
            Menu::Meeting | Menu::Dictation => {
                let kind = if menu == Menu::Dictation {
                    Kind::Dictation
                } else {
                    Kind::Meeting
                };
                let Ok(id) = value.parse::<ModelId>() else {
                    return;
                };
                if let Some(info) = self
                    .models
                    .available()
                    .iter()
                    .find(|m| m.id == id && !m.installed)
                {
                    if info.detached || self.models.transfer(id).is_some() {
                        self.download_for(id, Some(kind), cx);
                    } else {
                        self.models.panel.confirm = Some(Change::Download(kind, id));
                    }
                } else {
                    self.set_voice_model(id, kind, cx);
                }
                cx.notify();
                return;
            }
        };
        self.stage_voice(patch, cx);
    }

    pub(crate) fn download_percent(&self) -> Option<u8> {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(percent) = self.models.panel.cuda.percent() {
            return Some(percent);
        }
        self.models.progress().map(|(_, p)| p)
    }

    pub(crate) fn voice_blocked(&self) -> bool {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if self.models.panel.cuda.running() {
            return true;
        }
        self.busy()
            || self.asr.is_some()
            || !self.models.loading.is_empty()
            || self.models.panel.probe.is_some()
            || self.models.panel.removing.is_some()
    }

    pub(crate) fn voice_check_in_progress(&mut self, cx: &mut Context<Self>) -> bool {
        let l = self.lang;
        let message = if self.models.panel.probe.is_some() {
            l.t(
                "Дождитесь окончания проверки звука.",
                "Wait for the sound check to finish.",
            )
        } else if self.models.panel.removing.is_some() {
            l.t(
                "Дождитесь удаления модели.",
                "Wait for model removal to finish.",
            )
        } else {
            return false;
        };
        self.error = Some(message.into());
        cx.notify();
        true
    }

    fn voice_check(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.voice_blocked() || self.profile.library.is_preview() && id == ModelId::Openai {
            return;
        }
        let store = self.profile.model_store();
        let job = Arc::new(Job::default());
        let mut candidate = self.voice_values();
        if id == ModelId::Openai {
            candidate["keys"] = json!({"openai":self.provider_key("openai",cx)});
        }
        let probe = Probe::new(id, &candidate, self.lang);
        self.models.panel.report = None;
        self.models.panel.probe = Some((id, job.clone()));
        let worker = job.clone();
        let task = cx.background_spawn(async move { probe.run(store, &worker) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                let panel = &mut app.models.panel;
                panel.probe = None;
                if !job.canceled() {
                    panel.report =
                        Some((id, result.is_ok(), result.unwrap_or_else(|e| e.to_string())));
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn confirm_voice(&mut self, cx: &mut Context<Self>) {
        match self.models.panel.confirm.take() {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Some(Change::Cuda) if !self.voice_blocked() => self.change_cuda(true, cx),
            Some(Change::Download(kind, id)) => self.download_for(id, Some(kind), cx),
            Some(Change::Remove(info)) if !self.voice_blocked() && !cfg!(test) => {
                let store = self.profile.model_store();
                let id = info.id;
                self.models.panel.removing = Some(id);
                self.models.panel.report = None;
                let pool = self.media.speech.dictation_pool();
                let task = cx.background_spawn(async move {
                    pool.release();
                    store.remove(id, info.borrowed)
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update(cx, |app, cx| {
                        app.models.panel.removing = None;
                        if result.is_err() {
                            app.error = Some(
                                if info.borrowed {
                                    app.lang.t(
                                        "Не удалось отключить модель.",
                                        "Could not disconnect the model.",
                                    )
                                } else {
                                    app.lang.t(
                                        "Не удалось переместить модель в корзину.",
                                        "Could not move the model to the trash.",
                                    )
                                }
                                .into(),
                            );
                        }
                        app.refresh_models();
                        cx.notify();
                    })
                })
                .detach_and_log_err(cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelId::*, ModelInfo, language_patch};
    use serde_json::json;
    #[test]
    fn speech_language_replaces_legacy_only_and_keeps_chosen_and_working_models() {
        let installed = [Gigaam4, Whisper].map(|id| ModelInfo {
            id,
            bytes: 1,
            installed: true,
            detached: false,
            borrowed: false,
        });
        let prefs = json!({"meeting":"gigaam","dictation":"gigaam","meetingChosen":true,"dictationChosen":true});
        assert_eq!(
            language_patch(&prefs, "en", "ru", &installed),
            json!({"language":"en","meeting":"gigaam4","dictation":"parakeet"})
        );
        let prefs = json!({"meeting":"openai","dictation":"gigaam4"});
        assert_eq!(
            language_patch(&prefs, "en", "ru", &installed),
            json!({"language":"en"})
        );
        let prefs = json!({"meeting":"whisper","dictation":"parakeet","dictationChosen":true});
        assert_eq!(
            language_patch(&prefs, "auto", "ru", &installed),
            json!({"language":"auto","meeting":"gigaam4"})
        );
    }
}
