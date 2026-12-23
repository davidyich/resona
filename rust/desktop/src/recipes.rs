mod form;

use crate::{
    Phase, Resona,
    detail::Tab,
    settings::{ACTION_HEIGHT, GROUP_GAP},
    style::icon,
    workspace::Page,
};
use form::Draft;
use gpui::{prelude::*, *};
use resona_assistant::{
    self as assistant, HttpProvider, Recipe, RecipeJob, RecipeOutput, Recipes, Summaries,
    SummaryJob, SummaryOutput,
};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Default)]
pub struct Schedule {
    recipes: Recipes,
    summaries: Summaries,
    running: Option<String>,
    draft: Option<Draft>,
}

impl Schedule {
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn dismiss(&mut self) -> bool {
        self.draft.take().is_some()
    }
}

impl Drop for Schedule {
    fn drop(&mut self) {
        self.recipes.cancel();
        self.summaries.cancel();
    }
}

enum Work {
    Recipe(RecipeJob),
    Digest(SummaryJob),
}
enum Output {
    Recipe(RecipeOutput),
    Digest(SummaryOutput),
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Resona {
    pub fn start_schedule(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |app, cx| app.schedule_tick(cx)).is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
            }
        })
        .detach();
    }

    fn schedule_tick(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Library
            || self.erase.busy()
            || self.busy()
            || self.archive.busy()
            || self.profile.library.is_preview()
            || !self.profile.library.is_writable()
            || self.schedule.busy()
            || self.calendar.summary_busy()
            || self.profile.library.settings()["modelsReviewed"] != true
        {
            return;
        }
        let lib = &mut self.profile.library;
        let stamp = now();
        let jobs = &mut self.schedule;
        let work = jobs
            .summaries
            .due(lib, stamp)
            .map(|job| job.map(Work::Digest))
            .and_then(|job| {
                if job.is_none() {
                    jobs.recipes.due(lib, stamp).map(|v| v.map(Work::Recipe))
                } else {
                    Ok(job)
                }
            });
        match work {
            Ok(Some(job)) => self.run_work(job, false, cx),
            Err(err) => {
                self.error = Some(err.to_string());
                cx.notify();
            }
            Ok(None) => {}
        }
    }

    fn run_work(&mut self, job: Work, manual: bool, cx: &mut Context<Self>) {
        let title = match &job {
            Work::Recipe(job) => job.title(),
            Work::Digest(job) => job.title(),
        };
        self.schedule.running = Some(title.to_owned());
        let task = cx.background_spawn(async move {
            let provider = HttpProvider::default();
            match job {
                Work::Recipe(job) => job.run(&provider).map(Output::Recipe),
                Work::Digest(job) => job.run(&provider).map(Output::Digest),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.schedule.running = None;
                let saved = result.and_then(|out| match out {
                    Output::Recipe(v) => v.commit(&mut app.profile.library),
                    Output::Digest(v) => v.commit(&mut app.profile.library),
                });
                match saved {
                    Ok(id) if manual => {
                        app.page = Page::Library;
                        app.current = Some(id);
                        app.tab = Tab::Note;
                        app.editing = None;
                        app.search_open = false;
                    }
                    Ok(_) => app.schedule_tick(cx),
                    Err(assistant::Error::Cancelled) => {}
                    Err(e) => app.error = Some(e.to_string()),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub(crate) fn run_recipe(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.schedule.busy() || self.calendar.summary_busy() {
            return false;
        }
        match self
            .schedule
            .recipes
            .prepare(&self.profile.library, id, now())
        {
            Ok(job) => {
                self.run_work(Work::Recipe(job), true, cx);
                true
            }
            Err(err) => {
                self.error = Some(err.to_string());
                cx.notify();
                false
            }
        }
    }

    pub(crate) fn saved_recipes(&self) -> &[Value] {
        self.profile.library.settings()["recipes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn save_recipes(&mut self, next: Vec<Value>, cx: &mut Context<Self>) {
        let items = Value::Array(next);
        if !assistant::valid_recipes(&items) {
            self.error = Some(
                self.lang
                    .t(
                        "Проверьте название, инструкцию, источники и расписание.",
                        "Check the title, instructions, sources and schedule.",
                    )
                    .into(),
            );
        } else if let Err(e) = self
            .profile
            .library
            .update_settings(json!({"recipes":items}))
        {
            self.error = Some(e.to_string());
        } else {
            self.schedule.recipes.cancel();
            self.schedule.draft = None;
        }
        cx.notify();
    }

    pub fn recipe_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let add = l.t("Новый рецепт", "New recipe");
        let count = self.saved_recipes().len();
        self.settings_section(l.t("Рецепты ассистента","Assistant recipes"), Some(l.t(
                "Запускайте рецепт вручную или по расписанию. Ассистент создаст заметку по вашей инструкции.",
                "Run a recipe yourself or on a schedule to create a note from your instructions.")))
            .child(self.display_group()
                .when(count > 0, |d| d.child(self.recipe_list(cx)))
                .when(count < 50,|el|el.child(p.button("add-recipe",add).justify_start().h(px(ACTION_HEIGHT)).px(px(8.)).child(icon(include_bytes!("../art/Plus.svg"),16.).text_color(p.ink))
                    .child(add).on_click(cx.listener(|app,_,win,cx|app.edit_recipe(None,win,cx))))))
    }

    fn recipe_list(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let entries = self.saved_recipes();
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .children(entries.iter().enumerate().map(|(i, item)| {
                let title = item["title"].as_str().unwrap_or_default().to_owned();
                let id = item["id"].as_str().unwrap_or_default().to_owned();
                let active = self.schedule.running.as_ref() == Some(&title);
                let play = p
                    .secondary_action(
                        p.control(("run-recipe", i), title.clone()),
                        self.schedule.running.is_none(),
                    )
                    .flex_1()
                    .min_w_0()
                    .h(px(ACTION_HEIGHT))
                    .justify_start()
                    .px(px(10.))
                    .child(icon(include_bytes!("../art/PlayOutline.svg"), 15.).text_color(p.muted))
                    .child(if active { format!("{title}…") } else { title })
                    .when(self.schedule.running.is_none(), |el| {
                        el.on_click(cx.listener(move |app, _, _, cx| {
                            app.run_recipe(&id, cx);
                        }))
                    });
                div()
                    .flex()
                    .gap(px(6.))
                    .child(play)
                    .child(
                        p.button(("edit-recipe", i), l.t("Изменить рецепт", "Edit recipe"))
                            .size(px(ACTION_HEIGHT))
                            .child(icon(include_bytes!("../art/Pencil.svg"), 16.).text_color(p.ink))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.edit_recipe(Some(i), win, cx)
                            })),
                    )
                    .child(
                        p.button(("delete-recipe", i), l.t("Удалить рецепт", "Delete recipe"))
                            .size(px(ACTION_HEIGHT))
                            .child(icon(include_bytes!("../art/Trash2.svg"), 16.).text_color(p.ink))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let mut next = app.saved_recipes().to_vec();
                                if i < next.len() {
                                    next.remove(i);
                                    app.save_recipes(next, cx);
                                }
                            })),
                    )
            }))
    }

    pub fn recipe_modal(&self, size: Size<Pixels>, cx: &Context<Self>) -> Option<Div> {
        let draft = self.schedule.draft.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let width = px(580.).min(size.width - px(32.));
        let title = if draft.existing() {
            l.t("Изменить рецепт", "Edit recipe")
        } else {
            l.t("Новый рецепт", "New recipe")
        };
        let close = l.t("Закрыть", "Close");
        let body = div().id("recipe-fields").pr(crate::scrollbar::GUTTER);
        let (basics, body) = self.recipe_fields(body, draft, width, cx);
        let close_button = p
            .icon_button("close-recipe", close)
            .size(px(ACTION_HEIGHT))
            .flex_none()
            .track_focus(&draft.close)
            .child(icon(include_bytes!("../art/X.svg"), 16.).text_color(p.ink))
            .on_click(cx.listener(|app, _, win, cx| app.schedule.close(win, cx)));
        let panel = div()
            .id("recipe-dialog")
            .role(Role::Dialog)
            .aria_label(title)
            .track_focus(&draft.dialog)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(cx.listener(Self::recipe_key))
            .flex()
            .flex_col()
            .gap(px(16.))
            .w(width)
            .max_h(size.height - px(36.))
            .bg(p.card)
            .p(px(18.))
            .rounded(px(18.))
            .shadow(p.floating_shadow())
            .text_size(px(13.))
            .line_height(px(20.))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(basics)
                    .child(close_button),
            )
            .child(draft.scrollbar.wrap(
                div().mr(-crate::scrollbar::GUTTER),
                body,
                &draft.scroll,
                p.ink,
            ))
            .child(self.recipe_actions(draft, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(p.scrim())
                .map(crate::motion::shade)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, win, cx| {
                        app.schedule.back(win, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(p.enter("recipe-enter", panel, 200)),
        )
    }
}
