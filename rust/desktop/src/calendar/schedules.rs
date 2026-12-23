//! User schedules for automatic meeting summaries. The runner lives in
//! resona-assistant; the UI writes one period and never replaces other providers.
use super::*;
use crate::{
    editor::{Editor, EditorEvent},
    picker::{Cursor, Select},
    provider::{NAMES, effort_name},
    settings::ACTION_HEIGHT,
};
use resona_assistant::{PROVIDERS, default_model, effort_choices, validate_schedules};

#[cfg(all(test, windows))]
pub(super) mod render_test;

const PERIODS: [&str; 2] = ["daily", "weekly"];
const WEEKDAYS: [usize; 7] = [1, 2, 3, 4, 5, 6, 0];

pub(super) fn provider_name(id: &str) -> &'static str {
    NAMES[PROVIDERS
        .iter()
        .position(|&provider| provider == id)
        .unwrap_or_default()]
}
fn label(period: &str, l: Language) -> &'static str {
    if period == "daily" {
        l.t("Каждый день", "Daily")
    } else {
        l.t("Каждую неделю", "Weekly")
    }
}
fn weekday_name(n: usize, l: Language) -> &'static str {
    let n = n % 7;
    l.t(
        [
            "воскресенье",
            "понедельник",
            "вторник",
            "среда",
            "четверг",
            "пятница",
            "суббота",
        ][n],
        [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ][n],
    )
}
fn schedule(prefs: &Value, period: &str) -> Value {
    let mut slot = json!({"enabled":false,"since":0,"time":"18:00","weekday":5,"provider":"openai","model":"","prompt":""});
    if let Some(stored) = prefs["schedules"][period].as_object() {
        slot.as_object_mut().unwrap().extend(stored.clone());
    }
    slot
}
fn defaults_for(prefs: &Value, provider: &str) -> (String, String) {
    (
        prefs["models"][provider]
            .as_str()
            .or_else(|| default_model(provider))
            .unwrap_or_default()
            .into(),
        prefs["effort"][provider].as_str().unwrap_or("auto").into(),
    )
}

fn normalize_time(raw: &str) -> String {
    let t = raw.trim();
    if t.len() == 4 && t.as_bytes()[1] == b':' {
        format!("0{t}")
    } else {
        t.to_owned()
    }
}

// Validate the same complete settings shape as the TS main process, including
// defaults for a profile that has not saved any provider settings yet.
fn patch(prefs: &Value, period: &str, mut next: Value, now: i64) -> anyhow::Result<Value> {
    let before = schedule(prefs, period);
    next["time"] = normalize_time(next["time"].as_str().unwrap_or_default()).into();
    if next["enabled"] == true
        && (before["enabled"] != true
            || next["time"] != before["time"]
            || next["weekday"] != before["weekday"])
    {
        next["since"] = now.into();
    }
    let mut settings = json!({"uiLanguage":prefs["uiLanguage"],"keys":{}});
    for provider in PROVIDERS {
        // Validation needs to know whether a key exists, never its contents.
        if prefs["keys"][provider]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            settings["keys"][provider] = "present".into();
        }
        for kind in ["effort", "assistantEffort"] {
            settings[kind][provider] = prefs[kind][provider].as_str().unwrap_or("auto").into();
        }
    }
    for id in PERIODS {
        settings["schedules"][id] = if id == period {
            next.clone()
        } else {
            schedule(prefs, id)
        };
    }
    validate_schedules(&settings, Some(prefs))?;
    Ok(json!({"schedules":{(period):next}}))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Provider,
    Effort,
    Weekday,
}

pub(super) struct Draft {
    period: &'static str,
    original: Value,
    weekday: usize,
    provider: &'static str,
    effort: String,
    time: Entity<Editor>,
    model: Entity<Editor>,
    prompt: Entity<Editor>,
    save: FocusHandle,
    picker: Option<Picker>,
    cursor: Cursor,
    error: Option<String>,
}
fn input(
    value: String,
    label: String,
    hint: &'static str,
    multiline: bool,
    cx: &mut Context<Resona>,
) -> Entity<Editor> {
    let field = cx.new(|cx| {
        let field = Editor::new(value, hint.into(), multiline, cx).label(label);
        if multiline {
            field
        } else {
            field.selected_all()
        }
    });
    cx.subscribe(&field, |app, _, event, cx| {
        match event {
            EditorEvent::Escape => app.calendar.summary_draft = None,
            EditorEvent::Submit => app.save_summary_schedule(cx),
            EditorEvent::Change => {
                if let Some(draft) = &mut app.calendar.summary_draft {
                    draft.error = None;
                }
            }
        }
        cx.notify();
    })
    .detach();
    field
}
impl Draft {
    fn new(prefs: &Value, period: &'static str, l: Language, cx: &mut Context<Resona>) -> Self {
        let original = schedule(prefs, period);
        let inherit = original["model"] == "";
        let selected = if inherit {
            &prefs["provider"]
        } else {
            &original["provider"]
        };
        let provider = PROVIDERS
            .into_iter()
            .find(|&id| selected == id)
            .unwrap_or("openai");
        let (mut model, mut effort) = defaults_for(prefs, provider);
        if !inherit {
            model = original["model"].as_str().unwrap_or_default().into();
            if let Some(level) = original["effort"].as_str() {
                effort = level.into();
            }
        }
        let name = |what: &str| format!("{} · {what}", label(period, l));
        let hint = l.t(
            "Итоги, решения и задачи с ответственными и сроками",
            "Outcomes, decisions and action items with owners and deadlines",
        );
        Self {
            period,
            provider,
            effort,
            weekday: original["weekday"].as_u64().unwrap_or(5) as usize,
            time: input(
                original["time"].as_str().unwrap_or("18:00").into(),
                name(l.t("Время", "Time")),
                "18:00",
                false,
                cx,
            ),
            model: input(
                model,
                name(l.t("Модель", "Model")),
                l.t("Модель", "Model"),
                false,
                cx,
            ),
            prompt: input(
                original["prompt"].as_str().unwrap_or_default().into(),
                name(l.t("Промпт", "Prompt")),
                hint,
                true,
                cx,
            ),
            save: cx.focus_handle(),
            picker: None,
            cursor: Cursor::default(),
            original,
            error: None,
        }
    }

    fn value(&self, cx: &App) -> Value {
        let mut next = self.original.clone();
        let model = self.model.read(cx).value();
        next["enabled"] = true.into();
        next["time"] = self.time.read(cx).value().into();
        next["weekday"] = self.weekday.into();
        next["provider"] = self.provider.into();
        next["model"] = model.into();
        next["effort"] =
            if effort_choices(self.provider, model.trim()).contains(&self.effort.as_str()) {
                self.effort.as_str()
            } else {
                "auto"
            }
            .into();
        next["prompt"] = self.prompt.read(cx).value().into();
        next
    }
}

impl Resona {
    pub(super) fn edit_summary_schedule(
        &mut self,
        period: &'static str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = Draft::new(self.profile.library.settings(), period, self.lang, cx);
        draft.time.focus_handle(cx).focus(win, cx);
        self.calendar.summary_draft = Some(draft);
        cx.notify();
    }
    fn choose_summary_provider(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if let Some(form) = self.calendar.summary_draft.as_mut()
            && form.provider != id
        {
            let (model, effort) = defaults_for(self.profile.library.settings(), id);
            form.provider = id;
            form.effort = effort;
            form.error = None;
            form.model
                .update(cx, |field, cx| field.set_value(model, cx));
        }
    }

    fn summary_picker(&self, picker: Picker, draft: &Draft, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let efforts = effort_choices(draft.provider, draft.model.read(cx).value().trim());
        let (id, title, labels, selected): (_, _, Vec<SharedString>, _) = match picker {
            Picker::Provider => (
                "summary-provider",
                l.t("Провайдер выжимки", "Summary provider"),
                NAMES.into_iter().map(Into::into).collect(),
                PROVIDERS.iter().position(|&id| id == draft.provider),
            ),
            Picker::Effort => (
                "summary-effort",
                l.t("Рассуждения выжимки", "Summary reasoning"),
                efforts.iter().map(|id| effort_name(id, l).into()).collect(),
                efforts.iter().position(|&id| id == draft.effort.as_str()),
            ),
            Picker::Weekday => (
                "summary-weekday",
                l.t("День недели", "Weekday"),
                WEEKDAYS
                    .into_iter()
                    .map(|day| weekday_name(day, l).into())
                    .collect(),
                WEEKDAYS.iter().position(|&day| day == draft.weekday % 7),
            ),
        };
        self.select_field(
            Select {
                id,
                title,
                selected: selected.unwrap_or_default(),
                open: (draft.picker == Some(picker)).then_some(&draft.cursor),
                disabled: labels.len() == 1,
                labels,
                menu_width: 201.,
            },
            |app| {
                app.calendar
                    .summary_draft
                    .as_mut()
                    .map(|draft| &mut draft.cursor)
            },
            move |app, shown| {
                if let Some(draft) = app.calendar.summary_draft.as_mut() {
                    if shown {
                        draft.picker = Some(picker);
                    } else if draft.picker == Some(picker) {
                        draft.picker = None;
                    }
                }
            },
            move |app, index, cx| {
                let Some(draft) = app.calendar.summary_draft.as_mut() else {
                    return;
                };
                draft.picker = None;
                draft.error = None;
                match picker {
                    Picker::Provider => app.choose_summary_provider(PROVIDERS[index], cx),
                    Picker::Effort => draft.effort = efforts[index].into(),
                    Picker::Weekday => draft.weekday = WEEKDAYS[index],
                }
                cx.notify();
            },
            cx,
        )
    }
    fn write_summary_schedule(&mut self, period: &str, next: Value) -> anyhow::Result<()> {
        let lib = &mut self.profile.library;
        let change = patch(
            lib.settings(),
            period,
            next,
            jiff::Timestamp::now().as_millisecond(),
        )?;
        lib.update_settings(change)?;
        Ok(())
    }
    pub(super) fn save_summary_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(mut draft) = self.calendar.summary_draft.take() else {
            return;
        };
        let latest = schedule(self.profile.library.settings(), draft.period);
        let result = if latest != draft.original {
            Err(anyhow::anyhow!(
                "{}",
                self.lang.t(
                    "Расписание изменилось. Откройте настройки заново.",
                    "The schedule changed. Open the settings again."
                )
            ))
        } else {
            self.write_summary_schedule(draft.period, draft.value(cx))
        };
        if let Err(error) = result {
            draft.error = Some(error.to_string());
            self.calendar.summary_draft = Some(draft);
        }
        cx.notify();
    }
    fn toggle_summary_schedule(
        &mut self,
        period: &'static str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut s = schedule(self.profile.library.settings(), period);
        if s["enabled"] == true {
            s["enabled"] = false.into();
            if let Err(error) = self.write_summary_schedule(period, s) {
                self.error = Some(error.to_string());
            }
            cx.notify();
        } else {
            self.edit_summary_schedule(period, win, cx);
        }
    }

    pub(crate) fn summary_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let prefs = self.profile.library.settings();
        self.settings_section(l.t("Выжимки встреч","Meeting summaries"), Some(l.t(
            "ИИ получит текст встреч за день или семь дней. Итоги доступны в «Все записи → Выжимки» и в календаре за последний день периода.",
            "AI receives meeting text for the day or the past seven days. Find summaries under All recordings → Summaries and on the last day of the period in Calendar."
          )))
          .child(self.display_group()
            .children(PERIODS.into_iter().enumerate().map(|(index,period)|{
                let s=schedule(prefs,period);
                let name=label(period,l);
                let enabled=s["enabled"]==true;
                let time=s["time"].as_str().unwrap_or("18:00");
                let schedule_label=if period=="daily"{time.to_owned()}else{
                    format!("{} · {time}",weekday_name(s["weekday"].as_u64().unwrap_or(5) as usize,l))
                };
                let label = div().flex().w_full().min_w_0().items_center().gap(px(12.))
                    .child(div().font_weight(FontWeight::MEDIUM).truncate().child(name))
                    .when(enabled, |d| {
                        d.child(div().flex_1().min_w_0().truncate().text_right().text_color(p.muted).child(schedule_label))
                            .child(icon(include_bytes!("../../art/Pencil.svg"), 15.).text_color(p.muted))
                    });
                let edit = p.button(("schedule", index), name)
                    .h(px(ACTION_HEIGHT))
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .justify_start()
                    .child(self.appearance.observe(if period == "daily" {
                        "summary-daily-edit"
                    } else {
                        "summary-weekly-edit"
                    }, label))
                    .on_click(cx.listener(move |app, _, win, cx| app.edit_summary_schedule(period, win, cx)));
                let row = div().flex().items_center().gap(px(8.))
                    .child(edit)
                    .child(self.switch_control(period, name, enabled)
                        .on_click(cx.listener(move |app, _, win, cx| app.toggle_summary_schedule(period, win, cx))));
                self.appearance.observe(period,row)
            })))
    }

    pub(super) fn schedule_dialog(&self, draft: &Draft, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let period = label(draft.period, l);
        let group = |name: &'static str, field: Div| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .min_w_0()
                .gap(px(4.))
                .child(div().text_size(px(13.)).text_color(p.muted).child(name))
                .child(field)
        };
        let field = |id, editor: &Entity<Editor>, height| {
            self.appearance.observe(
                id,
                div().child(
                    self.setting_field(
                        div()
                            .min_w_0()
                            .h(px(height))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(9.))
                            .child(editor.clone()),
                    ),
                ),
            )
        };
        let row = || div().flex().flex_none().min_w_0().items_end().gap(px(8.));
        let when = row()
            .child(
                group(
                    l.t("Время", "Time"),
                    field("summary-time", &draft.time, ACTION_HEIGHT),
                )
                .w(px(78.)),
            )
            .when(draft.period == "weekly", |row| {
                row.child(
                    group(
                        l.t("День недели", "Weekday"),
                        self.summary_picker(Picker::Weekday, draft, cx),
                    )
                    .flex_1(),
                )
            })
            .child(
                group(
                    l.t("Провайдер", "Provider"),
                    self.summary_picker(Picker::Provider, draft, cx),
                )
                .flex_1(),
            );
        let model = row()
            .child(
                group(
                    l.t("Модель", "Model"),
                    field("summary-model", &draft.model, ACTION_HEIGHT),
                )
                .flex_1(),
            )
            .child(
                group(
                    l.t("Рассуждения", "Reasoning"),
                    self.summary_picker(Picker::Effort, draft, cx),
                )
                .w(relative(0.42)),
            );
        let cancel = l.t("Отмена", "Cancel");
        let save = l.t("Сохранить", "Save");
        let actions = div()
            .flex()
            .flex_none()
            .justify_end()
            .gap(px(8.))
            .child(
                p.button("summary-cancel", cancel)
                    .h(px(ACTION_HEIGHT))
                    .px(px(14.))
                    .child(cancel)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_calendar_overlay(win, cx);
                    })),
            )
            .child(
                p.primary(
                    p.control("summary-save", save).track_focus(&draft.save),
                    true,
                )
                .h(px(ACTION_HEIGHT))
                .px(px(14.))
                .child(save)
                .on_click(cx.listener(|app, _, win, cx| {
                    app.save_summary_schedule(cx);
                    if app.calendar.summary_draft.is_none() {
                        app.focus.focus(win, cx);
                    }
                })),
            );
        let first = draft.time.focus_handle(cx);
        let last = draft.save.clone();
        let form = div()
            .id("summary-schedule")
            .role(Role::Dialog)
            .aria_label(period)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(move |event: &KeyDownEvent, win, cx| {
                if event.keystroke.key != "tab" {
                    return;
                }
                if event.keystroke.modifiers.shift && first.is_focused(win) {
                    last.focus(win, cx);
                } else if !event.keystroke.modifiers.shift && last.is_focused(win) {
                    first.focus(win, cx);
                } else {
                    return;
                }
                win.prevent_default();
                cx.stop_propagation();
            })
            .w(px(480.))
            .max_w_full()
            .max_h_full()
            .bg(p.card)
            .rounded(px(18.))
            .p(px(18.))
            .shadow(p.floating_shadow())
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(period),
            )
            .child(crate::scrollbar::vertical(
                "summary-fields-scroll",
                div().mx(px(-5.)).my(px(-5.)),
                div()
                    .id("summary-fields")
                    .p(px(5.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(when)
                    .child(model)
                    .child(group(
                        l.t("Промпт", "Prompt"),
                        field("summary-prompt", &draft.prompt, 78.),
                    ))
                    .when_some(draft.error.clone(), |d, message| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(p.accent)
                                .child(message),
                        )
                    }),
                p.ink,
            ))
            .child(self.appearance.observe("summary-actions", actions));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(self.palette.scrim())
            .map(crate::motion::shade)
            .p(px(20.))
            .child(self.palette.enter("calendar-schedules-dialog", form, 200))
    }
}

#[cfg(test)]
mod tests {
    use super::{patch, schedule};
    use resona_library::Library;
    use serde_json::json;

    #[test]
    fn schedule_changes_only_reset_enrollment_for_time_or_weekday() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let mut daily = schedule(lib.settings(), "daily");
        daily["time"] = "9:30".into();
        daily["model"] = "gpt-5".into();
        daily["enabled"] = true.into();
        assert!(patch(lib.settings(), "daily", daily.clone(), 1000).is_err());
        lib.update_settings(json!({"keys":{"openai":"fixture"},"schedules":{"weekly":schedule(lib.settings(),"weekly")}}))?;
        let change = patch(lib.settings(), "daily", daily, 2000)?;
        assert_eq!(change["schedules"]["daily"]["since"], 2000);
        assert_eq!(change["schedules"]["daily"]["time"], "09:30");
        assert_eq!(change.as_object().unwrap().len(), 1);
        lib.update_settings(change)?;
        let mut next = schedule(lib.settings(), "daily");
        next["prompt"] = "Decisions".into();
        let change = patch(lib.settings(), "daily", next.clone(), 3000)?;
        assert_eq!(change["schedules"]["daily"]["since"], 2000);
        next["time"] = "24:30".into();
        assert!(patch(lib.settings(), "daily", next.clone(), 4000).is_err());
        next["time"] = "19:30".into();
        let change = patch(lib.settings(), "daily", next, 5000)?;
        lib.update_settings(change)?;
        drop(lib);
        let reopened = Library::open(dir.path())?;
        assert_eq!(reopened.settings()["schedules"]["daily"]["since"], 5000);
        assert_eq!(reopened.settings()["schedules"]["weekly"]["since"], 0);
        assert_eq!(reopened.settings()["keys"]["openai"], "fixture");
        Ok(())
    }

    #[test]
    fn validate_weekly_limits_and_disabled_provider_migration() -> anyhow::Result<()> {
        let mut prefs = json!({});
        let mut weekly = schedule(&prefs, "weekly");
        weekly["enabled"] = true.into();
        weekly["model"] = "gpt-5".into();
        prefs["schedules"]["weekly"] = weekly.clone();
        weekly["weekday"] = 0.into();
        assert_eq!(
            patch(&prefs, "weekly", weekly.clone(), 42)?["schedules"]["weekly"]["since"],
            42
        );
        weekly["prompt"] = "📚".repeat(3001).into();
        assert!(patch(&prefs, "weekly", weekly.clone(), 43).is_err());
        weekly["prompt"] = "📚".repeat(3000).into();
        weekly["provider"] = "deepseek".into();
        assert!(patch(&prefs, "weekly", weekly.clone(), 44).is_err());
        weekly["enabled"] = false.into();
        assert!(patch(&prefs, "weekly", weekly, 45).is_ok());
        Ok(())
    }
}
