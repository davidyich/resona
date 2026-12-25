mod board;
mod editor;
mod filters;
mod mark;
mod model;
mod spaces;

use crate::{
    Resona,
    style::{Language, Palette, icon},
};
use editor::Form;
use filters::{Filter, Filters};
use gpui::{prelude::*, *};
use jiff::{Timestamp, Zoned, tz::TimeZone};
use model::{
    Status, Task, TaskId, apply_status, locked, lookup, save_checked, status, statuses, string,
    strings, tasks,
};
use resona_library::objects::topic_key;
use std::{collections::HashSet, path::Path};

#[derive(Default)]
pub struct Tasks {
    board: bool,
    spaces: spaces::Spaces,
    done: board::DoneColumn,
    filters: Filters,
    editor: Option<Form>,
    scroll: ScrollHandle,
    drag_scroll_pending: bool,
    changes: Vec<mark::Change>,
}

impl Tasks {
    pub fn load(path: &Path) -> Self {
        let (board, done) = board::load_view(path);
        Self {
            board,
            done,
            ..Self::default()
        }
    }

    fn set_view(&mut self, path: &Path, board: bool) -> anyhow::Result<()> {
        board::save_view(path, board, self.done.collapsed())?;
        self.board = board;
        self.filters.dismiss();
        self.scroll = ScrollHandle::new();
        Ok(())
    }

    pub fn has_editor(&self) -> bool {
        self.editor.is_some() || self.spaces.editing()
    }
}

struct DragCard {
    title: String,
    palette: Palette,
}

impl Render for DragCard {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .font_family(crate::style::FONT)
            .max_w(px(224.))
            .rounded(px(12.))
            .bg(self.palette.card)
            .shadow(self.palette.floating_shadow())
            .p(px(12.))
            .text_color(self.palette.ink)
            .text_size(px(14.))
            .child(self.title.clone())
    }
}

fn scheduled_label(task: &Task<'_>, board: bool, l: Language) -> Option<String> {
    let date = task.topic["scheduledAt"]
        .as_i64()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())?
        .to_zoned(TimeZone::system());
    let day = date.day();
    let year = date.year();
    let current = year == Zoned::now().year();
    let short = board;
    let date_text = match l {
        Language::Ru => {
            let i = date.month() as usize - 1;
            let m = if short {
                [
                    "янв.",
                    "февр.",
                    "мар.",
                    "апр.",
                    "мая",
                    "июн.",
                    "июл.",
                    "авг.",
                    "сент.",
                    "окт.",
                    "нояб.",
                    "дек.",
                ][i]
            } else {
                [
                    "января",
                    "февраля",
                    "марта",
                    "апреля",
                    "мая",
                    "июня",
                    "июля",
                    "августа",
                    "сентября",
                    "октября",
                    "ноября",
                    "декабря",
                ][i]
            };
            if current {
                format!("{day} {m}")
            } else {
                format!("{day} {m} {year} г.")
            }
        }
        Language::En => {
            if short && current {
                format!("{} {day}", date.strftime("%b"))
            } else if short {
                format!("{} {day}, {year}", date.strftime("%b"))
            } else if current {
                format!("{} {day}", date.strftime("%B"))
            } else {
                format!("{} {day}, {year}", date.strftime("%B"))
            }
        }
    };
    Some(if board {
        date_text
    } else {
        format!("{date_text} · {}", date.strftime("%H:%M"))
    })
}

fn date_label(task: &Task<'_>, person: Option<&str>, l: Language) -> String {
    let mut label =
        scheduled_label(task, false, l).unwrap_or_else(|| l.t("Без даты", "No date").to_owned());
    if let Some(person) = person {
        label.push_str(" · ");
        label.push_str(person);
    }
    label
}

fn stage_icon(id: &str) -> &'static [u8] {
    match id {
        "todo" => include_bytes!("tasks/Circle.svg"),
        "active" => include_bytes!("tasks/CircleDashed.svg"),
        "done" => include_bytes!("tasks/CircleCheck.svg"),
        _ => include_bytes!("tasks/CircleDot.svg"),
    }
}

fn done_color(p: Palette) -> Hsla {
    rgb(if p.ink.l > 0.5 { 0x80dcaa } else { 0x147047 }).into()
}

impl Resona {
    pub(crate) fn tasks_scroll(&self) -> &ScrollHandle {
        &self.tasks.scroll
    }

    pub fn edit_task_by_id(
        &mut self,
        entry: &str,
        topic: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.profile.library.get(entry) else {
            return;
        };
        let id = TaskId {
            entry: entry.into(),
            topic: topic.into(),
            revision: source.updated_at,
        };
        self.open_task(Some(&id), false, win, cx);
    }

    fn set_task_status(&mut self, task: &TaskId, next: Option<&str>, cx: &mut Context<Self>) {
        if self.is_analyzing(&task.entry) || !self.profile.library.is_writable() {
            return;
        }
        let analyzing = self.analysis_ids().map(str::to_owned).collect();
        let lib = &mut self.profile.library;
        let list = statuses(lib.settings(), self.lang);
        let mut transition = None;
        let result = lookup(lib, task, self.lang)
            .map(|(entry, index)| entry.objects[index].clone())
            .and_then(|mut data| {
                let current = status(&data, &list);
                let target = next.unwrap_or(&list[(current + 1) % list.len()].id);
                if target == list[current].id || !list.iter().any(|stage| stage.id == target) {
                    return Ok(());
                }
                transition = Some((list[current].id.as_str(), target));
                apply_status(&mut data, target);
                save_checked(lib, Some(task), Some(data), self.lang, &[], &analyzing)
            });
        if let Err(message) = result {
            self.error = Some(message);
        } else if let Some((from, to)) = transition {
            self.animate_task_status(task, from, to);
        }
        cx.notify();
    }

    fn task_locked(&self, entry: &resona_library::Entry) -> bool {
        locked(entry) || !self.profile.library.is_writable() || self.is_analyzing(&entry.id)
    }

    fn scroll_task_board(&self, win: &Window, step: Pixels, cx: &mut Context<Self>) -> bool {
        let scroll = &self.tasks.scroll;
        let bounds = scroll.bounds();
        let pointer = win.mouse_position();
        if self.page != crate::Page::Tasks
            || !self.tasks.board
            || !cx.has_active_drag()
            || !bounds.contains(&pointer)
        {
            return false;
        }
        let distance = if pointer.x < bounds.left() + px(40.) {
            step
        } else if pointer.x > bounds.right() - px(40.) {
            -step
        } else {
            return false;
        };
        let mut offset = scroll.offset();
        let next = (offset.x + distance).clamp(-scroll.max_offset().x, px(0.));
        if offset.x == next {
            return false;
        }
        offset.x = next;
        scroll.set_offset(offset);
        cx.notify();
        true
    }

    fn continue_task_drag_scroll(&mut self, win: &Window, cx: &Context<Self>) {
        if self.tasks.drag_scroll_pending {
            return;
        }
        self.tasks.drag_scroll_pending = true;
        let this = cx.weak_entity();
        win.on_next_frame(move |win, cx| {
            let _ = this.update(cx, |app, cx| {
                app.tasks.drag_scroll_pending = false;
                if app.scroll_task_board(win, px(8.), cx) {
                    app.continue_task_drag_scroll(win, cx);
                }
            });
        });
    }

    pub(crate) fn object_task_checkbox(
        &self,
        entry: &resona_library::Entry,
        topic: &serde_json::Value,
        index: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let list = statuses(self.profile.library.settings(), self.lang);
        let item = Task {
            entry,
            topic,
            status: status(topic, &list),
        };
        self.task_checkbox(&item, &list[item.status], ("object-task-check", index), cx)
    }

    fn task_checkbox(
        &self,
        item: &Task<'_>,
        stage: &Status,
        id: impl Into<ElementId>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let l = self.lang;
        let lock = self.task_locked(item.entry);
        let label = format!(
            "{} · {}",
            stage.label,
            l.t("Следующий статус", "Next status")
        );
        let state = match stage.id.as_str() {
            "done" => Toggled::True,
            "todo" => Toggled::False,
            _ => Toggled::Mixed,
        };
        let key = item.id();
        self.palette
            .checkbox_frame(id, label.clone(), state, !lock)
            .tooltip(crate::appearance::hint(label, self.palette))
            .size(px(30.))
            .flex_none()
            .child(self.status_mark(&key, &stage.id, !lock))
            .when(!lock, |d| {
                d.on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.set_task_status(&key, None, cx)
                }))
            })
    }

    fn task_card(&self, item: &Task<'_>, stage: &Status, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let board = self.tasks.board;
        let id = item.id();
        let identity = SharedString::from(format!("{}:{}", id.entry, id.topic));
        let lock = self.task_locked(item.entry);
        let title = string(item.topic, "title").to_owned();
        let done = item.topic["done"] == true;
        let check = self
            .task_checkbox(item, stage, "task-check", cx)
            .when(!board, |d| d.mt(px(-6.)));
        let metadata = if board {
            board::metadata(item, l, p)
        } else {
            None
        };
        let content = p
            .control("task-open", title.clone())
            .flex_col()
            .items_start()
            .justify_center()
            .gap(px(3.))
            .flex_1()
            .min_w_0()
            .when(lock, |d| d.cursor_default().tab_stop(false))
            .when(board && !lock, |d| d.cursor_grab())
            .when(board, |d| {
                let hint = match &metadata {
                    Some((description, _)) => format!("{title}\n{description}"),
                    None => title.clone(),
                };
                d.min_h(px(30.))
                    .gap(px(2.))
                    .tooltip(crate::appearance::hint(hint, p))
            })
            .child(
                div()
                    .w_full()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(board, |d| {
                        // Reserve the second line for a date or priority when present.
                        let d = d.text_size(px(13.)).line_height(px(17.));
                        if metadata.is_some() {
                            d.truncate()
                        } else {
                            d.max_h(px(34.))
                                .whitespace_normal()
                                .text_ellipsis()
                                .line_clamp(2)
                        }
                    })
                    .when(done, |d| d.text_color(p.muted).line_through())
                    .child(title.clone()),
            )
            .when_some(metadata, |d, (description, row)| {
                d.aria_description(description).child(row)
            })
            .when(!board, |d| {
                d.child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .items_center()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .child(icon(include_bytes!("../art/CalendarDays.svg"), 12.))
                        .child(date_label(item, self.task_assignee_name(item.topic), l)),
                )
            })
            .when(!lock, |d| {
                let key = id.clone();
                d.on_click(
                    cx.listener(move |app, _, win, cx| app.open_task(Some(&key), false, win, cx)),
                )
            });
        let delete = p
            .control("remove-task", l.t("Удалить задачу", "Delete task"))
            .tooltip(crate::appearance::hint(
                l.t("Удалить задачу", "Delete task"),
                p,
            ))
            .size(px(30.))
            .when(board, |d| d.w(px(26.)).rounded(px(5.)))
            .flex_none()
            .text_color(p.muted)
            .opacity(0.)
            .group_hover("task", |d| d.opacity(1.))
            .focus(|d| d.opacity(1.))
            .hover(|d| d.text_color(rgb(0xcf293b)))
            .child(icon(include_bytes!("../art/Trash2.svg"), 15.))
            .when(lock, |d| d.cursor_default().tab_stop(false))
            .when(!lock, |d| {
                let key = id.clone();
                d.on_click(
                    cx.listener(move |app, _, win, cx| app.open_task(Some(&key), true, win, cx)),
                )
            });
        div()
            .id(identity)
            .group("task")
            .flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .items_start()
            .gap(px(6.))
            .rounded(px(12.))
            .py(px(8.))
            .px(px(6.))
            .my(px(4.))
            .when(board, |d| {
                d.rounded(px(6.))
                    .py(px(3.))
                    .px(px(3.))
                    .my(px(0.))
                    .gap(px(4.))
                    .bg(if p.glass { p.panel } else { p.bg })
            })
            .hover(|d| d.bg(if p.glass { p.active } else { p.bg }).shadow_sm())
            .when(lock, |d| d.opacity(0.55))
            .when(!lock, |d| {
                d.on_drag(id, move |_, _, _, cx| {
                    cx.new(|_| DragCard {
                        title: title.clone(),
                        palette: p,
                    })
                })
            })
            .child(check)
            .child(content)
            .child(delete)
    }

    pub fn tasks(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let state = &self.tasks;
        let board = state.board;
        let lib = &self.profile.library;
        let list = statuses(lib.settings(), l);
        let keys = state.spaces.keys();
        let mut all = tasks(lib, &list);
        if !keys.is_empty() {
            all.retain(|task| spaces::matches(task.topic, &keys));
        }
        let stage_options = list
            .iter()
            .map(|s| (s.id.clone(), s.label.clone()))
            .collect::<Vec<_>>();
        let projects = self.task_projects();
        let mut seen = HashSet::new();
        let tags = all
            .iter()
            .flat_map(|t| strings(t.topic, "tags"))
            .filter(|tag| seen.insert(tag.to_lowercase()))
            .map(|tag| (tag.to_owned(), format!("#{tag}")))
            .collect::<Vec<_>>();
        let stage = state.filters.value(Filter::Status, &stage_options);
        let tag = state.filters.value(Filter::Tag, &tags);
        let tag_lower = tag.to_lowercase();
        let project = state.filters.value(Filter::Project, &projects);
        let linked = self.task_project_members(project);
        let selected = all
            .iter()
            .filter(|task| {
                (stage.is_empty() || list[task.status].id == stage)
                    && (tag.is_empty()
                        || strings(task.topic, "tags").any(|s| s.to_lowercase() == tag_lower))
                    && (project.is_empty() || linked.contains(topic_key(task.topic).as_str()))
            })
            .collect::<Vec<_>>();
        let width = self.main_width();
        let narrow = width <= px(650.);
        let inset = px(10.) + (width * 0.038).clamp(px(16.), px(42.));
        let gap = if narrow { 5. } else { 8. };
        let segment = match (l, narrow) {
            (Language::Ru, true) => 60.,
            (Language::Ru, false) => 68.,
            (_, true) => 51.,
            (_, false) => 59.,
        };
        let group = self.segments("tasks-view", 2, usize::from(board), cx);
        let switch = group.row(8.).flex_none().children(
            [
                (false, l.t("Список", "List")),
                (true, l.t("Доска", "Board")),
            ]
            .map(|(next, label)| {
                group
                    .button(usize::from(next), label, |app, index, cx| {
                        if let Err(error) = app.tasks.set_view(app.profile.path(), index == 1) {
                            app.error = Some(error.to_string());
                        }
                        cx.notify();
                    })
                    .w(px(segment))
            }),
        );
        let add = |id: &'static str, empty: bool| {
            let title = l.t("Добавить задачу", "Add task");
            p.primary(p.control(id, title), lib.is_writable())
                .flex_none()
                .h(px(34.))
                .px(px(12.))
                .when(!empty, |d| {
                    d.ml_auto()
                        .when(narrow, |d| d.px(px(8.)).gap(px(4.)))
                        .child(icon(include_bytes!("../art/Plus.svg"), 15.))
                })
                .child(if empty {
                    title
                } else {
                    l.t("Добавить", "Add")
                })
                .on_click(cx.listener(|app, _, win, cx| app.open_task(None, false, win, cx)))
        };
        // Keep values readable with just one or two filters. Switch the
        // entire row to icons before three different values truncate alike.
        let filters = 1 + usize::from(!tags.is_empty()) + usize::from(!projects.is_empty());
        let add_width = if l == Language::Ru { 96. } else { 64. } + if narrow { 0. } else { 12. };
        let fixed = 6. + segment * 2. + add_width + gap * (filters + 1) as f32;
        let compact = width - inset * 2. < px(fixed + filters as f32 * 112.);
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(gap))
            .h(px(34.))
            .min_w_0()
            .child(switch)
            .child(self.task_filter(Filter::Status, stage_options, compact, cx))
            .when(!tags.is_empty(), |d| {
                d.child(self.task_filter(Filter::Tag, tags, compact, cx))
            })
            .when(!projects.is_empty(), |d| {
                d.child(self.task_filter(Filter::Project, projects, compact, cx))
            })
            .child(add("new-task", false));
        #[cfg(test)]
        let tools = self.appearance.observe("task-toolbar", tools);
        let mut content = div()
            .id("task-items")
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .when(!board, |d| d.flex_col())
            .when(board, |d| {
                d.mt(px(16.))
                    .overflow_x_scroll()
                    .gap(px(12.))
                    .items_start()
                    .on_drag_move(cx.listener(|app, _: &DragMoveEvent<TaskId>, win, cx| {
                        if app.scroll_task_board(win, px(24.), cx) {
                            app.continue_task_drag_scroll(win, cx);
                        }
                    }))
            });
        for (i, stage) in list.iter().enumerate() {
            let rows = selected
                .iter()
                .copied()
                .filter(|task| task.status == i)
                .collect::<Vec<_>>();
            if board {
                content = content.child(self.task_board_column(stage, rows, cx));
                continue;
            }
            if rows.is_empty() {
                continue;
            }
            let id = stage.id.clone();
            let header = div()
                .flex()
                .flex_none()
                .gap(px(8.))
                .items_center()
                .mb(px(6.))
                .when(stage.id == "done", |d| d.text_color(done_color(p)))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(stage.label.clone())
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(rows.len().to_string()),
                );
            let group = div()
                .id(SharedString::from(format!("task-column:{}", stage.id)))
                .role(Role::Group)
                .aria_label(stage.label.clone())
                .flex()
                .flex_col()
                .w_full()
                .flex_none()
                .mt(px(20.))
                .drag_over::<TaskId>(move |d, _, _, _| {
                    d.shadow(vec![
                        BoxShadow::new(px(0.), px(0.), p.accent)
                            .spread_radius(px(1.5))
                            .inset(),
                    ])
                })
                .on_drop(cx.listener(move |app, task: &TaskId, _, cx| {
                    app.set_task_status(task, Some(&id), cx)
                }))
                .child(header)
                .children(rows.into_iter().map(|task| self.task_card(task, stage, cx)));
            content = content.child(group);
        }
        let empty = selected.is_empty() && !board;
        if empty {
            content = content.child(
                self.appearance
                    .observe("empty-tasks", crate::workspace::empty_state())
                    .gap(px(15.))
                    .child(icon(include_bytes!("../art/ListTodo.svg"), 30.).text_color(p.muted))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(l.t("Задач пока нет", "No tasks yet")),
                    )
                    .child(add("empty-add-task", true)),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .px(inset)
            .pt(px(12.))
            .pb(if !empty {
                px(88.)
            } else if self.dock_visible() {
                self.dock_clearance
            } else {
                // The workspace already reserves the status bar.
                px(0.)
            })
            .child(tools)
            .children(
                self.space_agenda(state.spaces.tags(), cx)
                    .map(|d| d.mt(px(8.))),
            )
            .child(content)
    }
}
