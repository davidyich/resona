use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use resona_assistant::{
    self as assistant, HttpProvider, Message, NoteEdit, Provider, Question, Reference, Reply,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
#[cfg(all(
    test,
    any(windows, target_os = "macos"),
    feature = "gpu-probe",
    feature = "test-channel"
))]
mod flow_test;
mod mentions;
mod recipes;
mod sources;
#[cfg(all(test, windows))]
mod tests;
mod view;

struct Turn {
    id: u64,
    request: Question,
    task_space: Vec<String>,
    library: ChatLibrary,
    status: TurnStatus,
    reply: Option<Reply>,
    created: Vec<assistant::CreatedItem>,
    applied: bool,
    file: Option<(String, String, String)>,
    sources_trigger: FocusHandle,
}

enum TurnStatus {
    Preparing,
    Waiting,
    Saving,
    Failed(String),
    Canceled,
    Complete,
}

impl Turn {
    fn answer(&self) -> Option<&Reply> {
        matches!(self.status, TurnStatus::Complete)
            .then_some(self.reply.as_ref())
            .flatten()
    }

    fn working(&self) -> bool {
        matches!(
            self.status,
            TurnStatus::Preparing | TurnStatus::Waiting | TurnStatus::Saving
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ChatLibrary {
    profile: PathBuf,
    root: PathBuf,
    id: Option<String>,
}

impl ChatLibrary {
    fn current(app: &Resona) -> Self {
        let root = app.profile.library.root();
        Self {
            profile: app.profile.path().into(),
            root: root.into(),
            id: resona_library::read_marker(root).ok(),
        }
    }
}

struct Draft {
    text: String,
    references: Vec<Reference>,
}

#[derive(Default, PartialEq, Eq)]
struct Visibility {
    enabled: bool,
    provider: String,
    model: String,
    objects: bool,
    tasks: bool,
    dictations: bool,
    mode: String,
}

pub struct Chat {
    language: Language,
    pub(crate) drafts: crate::notes::Drafts,
    pub active: bool,
    pub field: Entity<Editor>,
    turns: Vec<Turn>,
    pending: Option<Task<()>>,
    references: Vec<Reference>,
    mentions: mentions::Mentions,
    recipes: recipes::Picker,
    sources: Option<sources::Menu>,
    recipe: Option<String>,
    note_edit: Option<NoteEdit>,
    previous: Option<Draft>,
    generation: u64,
    log: ScrollHandle,
    scrollbar: crate::scrollbar::Scrollbar,
    visibility: Option<(u64, Visibility)>,
    hint_hidden: bool,
    saved_mode: Option<(bool, bool)>,
}
const FILE: &str = "resona.assistant-ui.v1.json";

impl Chat {
    pub(crate) fn has_document(&self, id: u64) -> bool {
        self.turns
            .iter()
            .any(|t| t.id == id && t.answer().is_some_and(|r| r.document.is_some()))
    }
    pub(crate) fn created_document(&mut self, id: u64, entry: &str, topic: &str, name: String) {
        if let Some(t) = self.turns.iter_mut().find(|t| t.id == id)
            && let Some(reply) = t.reply.as_mut()
        {
            reply.document = None;
            t.file = Some((entry.into(), topic.into(), name));
        }
    }
    pub(crate) fn has_proposal(&self, id: &str) -> bool {
        self.turns.iter().any(|t| {
            t.answer()
                .and_then(|r| r.proposal.as_ref())
                .is_some_and(|p| p["id"] == id)
        })
    }
    pub(crate) fn created_proposal(&mut self, id: &str) {
        if let Some(t) = self.turns.iter_mut().find(|t| {
            t.answer()
                .and_then(|r| r.proposal.as_ref())
                .is_some_and(|p| p["id"] == id)
        }) && let Some(reply) = t.reply.as_mut()
        {
            reply.proposal = None;
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn new(l: Language, cx: &mut Context<Resona>) -> Self {
        let field = cx.new(|cx| {
            Editor::new(
                String::new(),
                l.t("Спросить… @ для выбора", "Ask… @ to choose").into(),
                false,
                cx,
            )
            .label(l.t("Вопрос ассистенту", "Ask assistant"))
            .inline(true, Some(2000))
            .search()
        });
        cx.observe(&field, |app, field, cx| {
            if app.chat.active && app.chat.mentions.observe(field.read(cx)) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&field, |app, _, event, cx| {
            match event {
                EditorEvent::Submit => app.ask(cx),
                EditorEvent::Escape if app.chat.busy() => app.cancel_chat(cx),
                EditorEvent::Escape => app.collapse_chat(),
                EditorEvent::Change => {
                    app.chat.mentions.changed();
                    app.search_open = true;
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            language: l,
            drafts: Default::default(),
            active: false,
            field,
            turns: vec![],
            pending: None,
            references: vec![],
            mentions: Default::default(),
            recipes: recipes::Picker::new(cx),
            sources: None,
            recipe: None,
            note_edit: None,
            previous: None,
            generation: 0,
            log: ScrollHandle::new(),
            scrollbar: Default::default(),
            visibility: None,
            hint_hidden: false,
            saved_mode: None,
        }
    }

    fn reset_composer(&mut self, cx: &mut Context<Resona>) {
        let restored = self.previous.take().unwrap_or_else(|| Draft {
            text: String::new(),
            references: Vec::new(),
        });
        self.field
            .update(cx, |field, cx| field.set_value(restored.text, cx));
        self.references = restored.references;
        self.note_edit = None;
        self.mentions.hide();
    }
    fn clear_history(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.turns.clear();
        self.pending = None;
        self.sources = None;
        self.log = ScrollHandle::new();
    }
    pub fn clear(&mut self, cx: &mut Context<Resona>) {
        self.clear_history();
        self.visibility = None;
        self.previous = None;
        self.mentions = Default::default();
        self.recipes.dismiss();
        self.recipe = None;
        self.reset_composer(cx);
        cx.notify();
    }
    pub(crate) fn invalidate_model(&mut self, cx: &mut Context<Resona>) {
        let pending = self.chat_pending().map(|index| self.turns.remove(index));
        self.clear_history();
        if let Some(mut pending) = pending {
            pending.status = TurnStatus::Canceled;
            pending.reply = None;
            self.turns.push(pending);
        }
        if self.previous.is_some() {
            self.reset_composer(cx);
        }
        self.references.clear();
        self.mentions = Default::default();
        self.visibility = None;
    }
    fn chat_pending(&self) -> Option<usize> {
        self.turns.iter().rposition(Turn::working)
    }
    fn save_mode(&self, profile: &Path) -> anyhow::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(profile)?;
        let mode = if self.active { "assistant" } else { "search" };
        serde_json::to_writer(
            &mut file,
            &json!({"libraryMode":mode,"resona.assistantHintDismissed":self.hint_hidden}),
        )?;
        file.persist(profile.join(FILE))?;
        Ok(())
    }
}

impl Resona {
    pub(crate) fn request_note_edit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.chat.busy()
            || !self.chat_available()
            || !self.commit_inline(cx)
            || !self.stage_pending_note(cx)
        {
            return;
        }
        let Some(e) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        else {
            return;
        };
        if e.status != "ready"
            || e.kind == "dictation"
            || self.is_analyzing(&e.id)
            || e.extra.get("objectRecord") == Some(&Value::Bool(true))
        {
            return;
        }
        let notes = self
            .editing
            .as_ref()
            .map_or_else(|| e.notes.clone(), |f| f.read(cx).value().to_owned());
        let edit = NoteEdit {
            entry_id: e.id.clone(),
            revision: e.updated_at,
            notes,
        };
        let chat = &mut self.chat;
        if chat.note_edit.is_none() {
            chat.previous = Some(Draft {
                text: chat.field.read(cx).value().into(),
                references: std::mem::take(&mut chat.references),
            });
        }
        if chat
            .note_edit
            .as_ref()
            .is_none_or(|prev| prev.entry_id != e.id)
        {
            chat.references = vec![Reference::entry(&e.id)];
            let prompt = self.lang.t("Отредактируй заметки. ", "Edit the notes. ");
            chat.field.update(cx, |field, cx| {
                field.set_value(prompt.into(), cx);
                field.place_caret(prompt.len(), win, cx);
            });
        }
        chat.note_edit = Some(edit);
        chat.active = true;
        chat.mentions.hide();
        self.search_open = true;
        chat.field.focus_handle(cx).focus(win, cx);
        cx.notify();
    }

    fn apply_note_edit(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.chat.turns.get(index).filter(|turn| !turn.applied) else {
            return;
        };
        let Some(edit) = turn.request.note_edit.clone() else {
            return;
        };
        let Some(answer) = turn.answer().map(|r| r.answer.clone()) else {
            return;
        };
        if self.stage_note(&edit, &answer, win, cx) {
            self.chat.turns[index].applied = true;
        } else {
            self.error = Some(
                self.lang
                    .t(
                        "Откройте исходную запись. Если текст изменился, запросите правку заново.",
                        "Open the original recording. If the text changed, request a new edit.",
                    )
                    .into(),
            );
        }
        cx.notify();
    }

    pub fn chat_available(&self) -> bool {
        let p = self.profile.library.settings();
        if p["assistantEnabled"] != true {
            return false;
        }
        let provider = p["assistantProvider"].as_str().unwrap_or("openai");
        assistant::endpoint(provider).is_some()
            && p["keys"][provider]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            && p["assistantModel"]
                .as_str()
                .or_else(|| p["assistantModels"][provider].as_str())
                .or_else(|| assistant::default_model(provider))
                .is_some_and(|s| !s.trim().is_empty())
    }
    fn refresh_chat_preferences(&mut self, cx: &mut Context<Self>) {
        let l = self.lang;
        if self.chat.language != l {
            self.chat.language = l;
            self.chat.field.update(cx, |field, cx| {
                field.relabel(
                    l.t("Вопрос ассистенту", "Ask assistant"),
                    l.t("Спросить… @ для выбора", "Ask… @ to choose"),
                    cx,
                );
            });
        }
        let revision = self.profile.library.revision();
        let profile = self.profile.path();
        if self
            .chat
            .visibility
            .as_ref()
            .is_none_or(|(v, _)| *v != revision)
        {
            let prefs = self.profile.library.settings();
            let visibility = Visibility {
                enabled: self.chat_available(),
                provider: prefs["assistantProvider"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
                model: prefs["assistantModel"].as_str().unwrap_or_default().into(),
                objects: prefs["showObjects"] == true,
                tasks: prefs["showTasks"] != false,
                dictations: prefs["showDictations"] != false,
                mode: prefs["objectMode"].as_str().unwrap_or_default().into(),
            };
            let chat = &mut self.chat;
            if chat.saved_mode.is_none() {
                if let Some(v) = std::fs::read(profile.join(FILE))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                {
                    chat.active = v["libraryMode"] == "assistant" && visibility.enabled;
                    chat.hint_hidden = v["resona.assistantHintDismissed"] == true;
                }
                chat.saved_mode = Some((chat.active, chat.hint_hidden));
            }
            if chat
                .visibility
                .as_ref()
                .is_some_and(|(_, v)| *v != visibility)
            {
                chat.invalidate_model(cx);
            }
            chat.visibility = Some((revision, visibility));
        }
        let chat = &mut self.chat;
        if chat.visibility.as_ref().is_some_and(|(_, v)| !v.enabled) {
            chat.active = false;
        }
        let mode = (chat.active, chat.hint_hidden);
        if chat.saved_mode != Some(mode) {
            chat.saved_mode = Some(mode);
            if let Err(e) = chat.save_mode(profile) {
                self.error = Some(e.to_string());
            }
        }
    }

    fn collapse_chat(&mut self) {
        self.chat.recipes.dismiss();
        self.chat.sources = None;
        if self.chat.active
            && self.chat.turns.is_empty()
            && !self.chat.busy()
            && !self.chat.mentions.open()
        {
            self.chat.hint_hidden = true;
        }
        self.search_open = false;
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        self.ask_with(HttpProvider::default(), cx)
    }

    fn ask_with(&mut self, provider: impl Provider + Send + 'static, cx: &mut Context<Self>) {
        let question = self.chat.field.read(cx).value().trim().to_owned();
        if !self.chat_available() || question.is_empty() || self.chat.busy() {
            return;
        }
        let lib = &self.profile.library;
        let before = self.chat.references.len();
        self.chat.references.retain(|r| r.title(lib).is_some());
        if before != self.chat.references.len() {
            if self.chat.note_edit.as_ref().is_some_and(|edit| {
                self.chat.references.first() != Some(&Reference::entry(&edit.entry_id))
            }) {
                self.chat.reset_composer(cx);
            }
            self.error = Some(
                self.lang
                    .t(
                        "Один из источников больше недоступен. Проверьте выбор.",
                        "A source is no longer available. Review your selection.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let task_space = self.task_space_context().to_vec();
        let history = if self.chat.note_edit.is_some() {
            vec![]
        } else {
            let recent = self
                .chat
                .turns
                .iter()
                .rev()
                .filter(|t| t.request.note_edit.is_none() && t.task_space == task_space)
                .filter_map(|t| t.answer().map(|reply| (t, reply)))
                .take(3)
                .collect::<Vec<_>>();
            recent
                .into_iter()
                .rev()
                .flat_map(|(t, reply)| {
                    [
                        Message {
                            role: "user".into(),
                            content: t.request.question.chars().take(1000).collect(),
                        },
                        Message {
                            role: "assistant".into(),
                            content: reply.answer.chars().take(1000).collect(),
                        },
                    ]
                })
                .collect()
        };
        let request = Question {
            question,
            history,
            references: self.chat.references.clone(),
            note_edit: self.chat.note_edit.clone(),
        };
        let library = ChatLibrary::current(self);
        let id = self.chat.generation.wrapping_add(1);
        if self.chat.turns.len() == 12 {
            self.chat.turns.remove(0);
        }
        // A retry belongs to the space where this message was sent.
        self.chat.turns.push(Turn {
            id,
            task_space,
            request,
            library,
            status: TurnStatus::Preparing,
            reply: None,
            created: Vec::new(),
            applied: false,
            file: None,
            sources_trigger: cx.focus_handle().tab_stop(true),
        });
        self.chat.reset_composer(cx);
        self.search_open = true;
        self.run_chat(id, provider, cx);
    }

    fn cancel_chat(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.chat.chat_pending() {
            self.chat.turns[index].status = TurnStatus::Canceled;
            self.chat.generation = self.chat.generation.wrapping_add(1);
            self.chat.pending = None;
            cx.notify();
        }
    }

    fn retry_chat(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.chat.busy() || !self.chat_available() {
            return;
        }
        if let Some(turn) = self.chat.turns.iter().find(|t| t.id == id)
            && matches!(turn.status, TurnStatus::Failed(_) | TurnStatus::Canceled)
        {
            self.run_chat(id, HttpProvider::default(), cx);
        }
    }

    fn run_chat(
        &mut self,
        id: u64,
        provider: impl Provider + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.chat.turns.iter().position(|t| t.id == id) else {
            return;
        };
        if self.chat.turns[index].library != ChatLibrary::current(self) {
            self.chat.turns[index].status = TurnStatus::Failed(
                self.lang
                    .t("Библиотека изменилась.", "The library changed.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let lib = &self.profile.library;
        let model = match assistant::Model::from_settings(lib.settings(), true) {
            Ok(model) => model,
            Err(error) => {
                self.chat.turns[index].status = TurnStatus::Failed(error.to_string());
                cx.notify();
                return;
            }
        };
        let can_write = lib.is_writable() && !lib.is_preview();
        let turn = &mut self.chat.turns[index];
        let request = turn.request.clone();
        let task_space = turn.task_space.clone();
        let snapshot = lib.read_snapshot();
        let reply = turn.reply.clone();
        turn.status = if reply.is_some() {
            TurnStatus::Saving
        } else {
            TurnStatus::Preparing
        };
        let library = turn.library.clone();
        self.chat.generation = self.chat.generation.wrapping_add(1);
        let generation = self.chat.generation;
        self.chat.mentions.hide();
        self.chat.sources = None;
        self.chat.log.scroll_to_item(reply_row(index));
        let current = move |app: &Resona| {
            ChatLibrary::current(app) == library
                && app.chat_available()
                && assistant::Model::from_settings(app.profile.library.settings(), true)
                    .is_ok_and(|active| active == model)
        };
        self.chat.pending = Some(cx.spawn(async move |this, cx| {
            let result = if let Some(reply) = reply {
                Ok(reply)
            } else {
                match cx
                    .background_spawn(async move {
                        assistant::prepare_in_task_space(&snapshot, &request, &task_space)
                    })
                    .await
                {
                    Ok(job) => {
                        let running = this
                            .update(cx, |app, cx| {
                                if app.chat.generation != generation {
                                    return false;
                                }
                                if !current(app) {
                                    app.chat_context_changed(index, cx);
                                    return false;
                                }
                                app.chat.turns[index].status = TurnStatus::Waiting;
                                cx.notify();
                                true
                            })
                            .unwrap_or(false);
                        if !running {
                            return;
                        }
                        cx.background_spawn(async move { job.run(&provider) }).await
                    }
                    Err(error) => Err(error),
                }
            };
            let saving = result.as_ref().is_ok_and(|reply| reply.creation.is_some());
            if saving {
                let ready = this
                    .update(cx, |app, cx| {
                        if app.chat.generation != generation {
                            return false;
                        }
                        let turn = &mut app.chat.turns[index];
                        turn.status = TurnStatus::Saving;
                        turn.reply = result.as_ref().ok().cloned();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !ready {
                    return;
                }
                // Present the saving state before obtaining exclusive access to the library.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(32))
                    .await;
            }
            let _ = this.update(cx, |app, cx| {
                if app.chat.generation != generation {
                    return;
                }
                if !current(app) {
                    app.chat_context_changed(index, cx);
                    return;
                }
                app.finish_chat(index, result, can_write, cx);
            });
        }));
        cx.notify();
    }

    fn chat_context_changed(&mut self, index: usize, cx: &mut Context<Self>) {
        self.chat.turns[index].status = TurnStatus::Failed(
            self.lang
                .t(
                    "Библиотека или настройки ассистента изменились.",
                    "The library or assistant settings changed.",
                )
                .into(),
        );
        self.chat.pending = None;
        cx.notify();
    }

    fn finish_chat(
        &mut self,
        index: usize,
        result: assistant::Result<Reply>,
        can_write: bool,
        cx: &mut Context<Self>,
    ) {
        self.chat.pending = None;
        let turn = &mut self.chat.turns[index];
        let mut reply = match result {
            Ok(reply) => reply,
            Err(error) => {
                turn.status =
                    TurnStatus::Failed(crate::media::localized(self.lang, error.to_string()));
                cx.notify();
                return;
            }
        };
        if let Some(batch) = &reply.creation {
            let lib = &mut self.profile.library;
            if !can_write || lib.is_preview() || !lib.is_writable() {
                turn.status = TurnStatus::Failed(
                    self.lang
                        .t(
                            "Библиотека доступна только для чтения. Записи пока не сохранены.",
                            "The library is read-only. Entries have not been saved.",
                        )
                        .into(),
                );
                turn.reply = Some(reply);
                cx.notify();
                return;
            }
            match batch.apply(lib) {
                Ok(created) => {
                    reply.answer = creation_summary(&created, self.lang);
                    reply.creation = None;
                    turn.created = created;
                }
                Err(error) => {
                    turn.status =
                        TurnStatus::Failed(crate::media::localized(self.lang, error.to_string()));
                    turn.reply = Some(reply);
                    cx.notify();
                    return;
                }
            }
        }
        turn.reply = Some(reply);
        turn.status = TurnStatus::Complete;
        // The reply is its own scroll item. Anchor its first line even if the
        // full Markdown and its actions are taller than the viewport.
        let log = &self.chat.log;
        let row = reply_row(index);
        // Keep the user's place if they have scrolled back to an older reply
        // or are inspecting its sources while a new answer is being prepared.
        if self.chat.sources.is_none()
            && log.bounds_for_item(row).is_none_or(|bounds| {
                let bottom = bounds.bottom() + log.offset().y;
                bottom <= log.bounds().bottom() + px(2.) && bottom > log.bounds().top()
            })
        {
            log.scroll_to_top_of_item(row);
        }
        cx.notify();
    }
}

fn reply_row(turn_index: usize) -> usize {
    // Each turn contributes a question followed by a status or a reply.
    turn_index * 2 + 1
}

fn creation_summary(created: &[assistant::CreatedItem], l: Language) -> String {
    let new = created.iter().filter(|item| item.created).count();
    let old = created.len() - new;
    if new > 0 && old == 0 && created.iter().all(|item| item.kind == "task") {
        return match l {
            Language::Ru if new == 1 => "Задача создана.".into(),
            Language::Ru if new == 21 => "Создана 21 задача.".into(),
            Language::Ru if matches!(new, 2..=4 | 22..=24) => format!("Созданы {new} задачи."),
            Language::Ru => format!("Создано {new} задач."),
            Language::En if new == 1 => "Task created.".into(),
            Language::En => format!("Created {new} tasks."),
            Language::Es if new == 1 => "Tarea creada.".into(),
            Language::Es => format!("Se crearon {new} tareas."),
            Language::Pt if new == 1 => "Tarefa criada.".into(),
            Language::Pt => format!("Foram criadas {new} tarefas."),
            Language::Zh => format!("已创建 {new} 个任务。"),
        };
    }
    match (l, new, old) {
        (Language::Ru, 0, _) => format!("Записей в библиотеке: {old}."),
        (Language::En, 0, _) => format!("Entries already in the library: {old}."),
        (Language::Es, 0, _) => format!("Entradas que ya estaban en la biblioteca: {old}."),
        (Language::Pt, 0, _) => format!("Entradas que já estavam na biblioteca: {old}."),
        (Language::Zh, 0, _) => format!("资料库中已有 {old} 个条目。"),
        (Language::Ru, _, 0) => format!("Создано записей: {new}."),
        (Language::En, _, 0) => format!("Entries created: {new}."),
        (Language::Es, _, 0) => format!("Entradas creadas: {new}."),
        (Language::Pt, _, 0) => format!("Entradas criadas: {new}."),
        (Language::Zh, _, 0) => format!("已创建 {new} 个条目。"),
        (Language::Ru, _, _) => format!("Создано записей: {new}. Уже в библиотеке: {old}."),
        (Language::En, _, _) => format!("Entries created: {new}. Already in the library: {old}."),
        (Language::Es, _, _) => format!("Entradas creadas: {new}. Ya en la biblioteca: {old}."),
        (Language::Pt, _, _) => format!("Entradas criadas: {new}. Já na biblioteca: {old}."),
        (Language::Zh, _, _) => format!("已创建 {new} 个条目，资料库中已有 {old} 个条目。"),
    }
}
