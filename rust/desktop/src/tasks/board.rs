use super::{Resona, Status, Task, TaskId, done_color, scheduled_label, stage_icon, string};
use crate::{
    appearance::hint,
    style::{Language, Palette, icon, tabular_numbers},
};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, path::Path, rc::Rc, time::Instant};

const VIEW_FILE: &str = "tasks-view.json";
const COLUMN_MIN: f32 = 196.;
const HEADER_HEIGHT: f32 = 44.;
const COLUMN_INSET: f32 = 6.;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum View {
    #[default]
    List,
    Board,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum SavedView {
    Legacy(View),
    WithBoard {
        view: View,
        #[serde(default)]
        done_collapsed: bool,
    },
}

pub(super) fn load_view(path: &Path) -> (bool, DoneColumn) {
    let (view, collapsed) = match std::fs::read(path.join(VIEW_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedView>(&bytes).ok())
    {
        Some(SavedView::WithBoard {
            view,
            done_collapsed,
        }) => (view, done_collapsed),
        Some(SavedView::Legacy(view)) => (view, false),
        None => (View::default(), false),
    };
    (
        matches!(view, View::Board),
        DoneColumn {
            collapsed,
            ..DoneColumn::default()
        },
    )
}

pub(super) fn save_view(path: &Path, board: bool, done_collapsed: bool) -> anyhow::Result<()> {
    let view = if board { View::Board } else { View::List };
    let saved = if done_collapsed {
        SavedView::WithBoard {
            view,
            done_collapsed,
        }
    } else {
        SavedView::Legacy(view)
    };
    let mut file = tempfile::NamedTempFile::new_in(path)?;
    serde_json::to_writer(&mut file, &saved)?;
    file.persist(path.join(VIEW_FILE))?;
    Ok(())
}

#[derive(Default)]
pub(super) struct DoneColumn {
    collapsed: bool,
    transition: Option<(Instant, f32)>,
    body_height: Rc<Cell<Pixels>>,
}

impl DoneColumn {
    pub(super) fn collapsed(&self) -> bool {
        self.collapsed
    }

    fn toggle(&mut self, now: Instant, reduce_motion: bool) {
        let current = self.openness(now, reduce_motion);
        self.collapsed = !self.collapsed;
        self.transition = (!reduce_motion).then_some((now, current));
    }

    fn target(&self) -> f32 {
        if self.collapsed { 0. } else { 1. }
    }

    fn openness(&self, now: Instant, reduce_motion: bool) -> f32 {
        let target = self.target();
        if let Some((start, from)) = self.transition
            && !reduce_motion
        {
            let duration = 0.180 * (target - from).abs();
            let elapsed = now.duration_since(start).as_secs_f32();
            if elapsed < duration {
                return from
                    + (target - from) * crate::motion::easing(elapsed / duration, 0.22, 0.8, 0.26);
            }
        }
        target
    }
}

impl Resona {
    pub(super) fn task_board_column(
        &self,
        stage: &Status,
        rows: Vec<&Task<'_>>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let id = stage.id.clone();
        let done = id == "done";
        let collapsed = done && self.tasks.done.collapsed();
        let openness = if done {
            self.tasks.done.openness(
                Instant::now(),
                resona_platform::preferences::current().reduce_motion,
            )
        } else {
            1.
        };
        let changing = done && openness != self.tasks.done.target();
        let background = column_background(p, &id);
        let stage_color = match id.as_str() {
            "active" => active_color(p),
            "done" => done_color(p),
            _ => p.muted,
        };
        let count = rows.len();
        let count_text = || {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(p.muted)
                .font_features(tabular_numbers())
                .child(count.to_string())
        };
        let label = || {
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(stage.label.clone())
        };
        let header = if done {
            let action = if collapsed {
                self.lang.t("Развернуть «Готово»", "Expand Done")
            } else {
                self.lang.t("Свернуть «Готово»", "Collapse Done")
            };
            let accessible = format!("{action} ({count})");
            p.button("task-done-toggle", accessible.clone())
                .aria_expanded(!collapsed)
                .tooltip(hint(accessible, p))
                .h(px(HEADER_HEIGHT))
                .flex_none()
                .w_full()
                .justify_start()
                .gap(px(6.))
                .px(px(4.))
                .rounded(px(6.))
                .text_size(px(13.))
                .child(icon(stage_icon("done"), 14.).text_color(stage_color))
                .child(label())
                .child(count_text())
                .child(div().flex_1())
                .child(
                    icon(
                        if collapsed {
                            include_bytes!("../../art/ChevronDown.svg")
                        } else {
                            include_bytes!("../../art/ChevronUp.svg")
                        },
                        14.,
                    )
                    .text_color(p.muted),
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    let done = &mut app.tasks.done;
                    match save_view(app.profile.path(), app.tasks.board, !done.collapsed()) {
                        Ok(()) => done.toggle(
                            Instant::now(),
                            resona_platform::preferences::current().reduce_motion,
                        ),
                        Err(error) => app.error = Some(error.to_string()),
                    }
                    cx.notify();
                }))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(HEADER_HEIGHT))
                .px(px(4.))
                .gap(px(6.))
                .text_size(px(13.))
                .child(icon(stage_icon(&id), 14.).text_color(stage_color))
                .child(label())
                .child(count_text())
                .into_any_element()
        };
        let header_height = px(HEADER_HEIGHT + 2. * COLUMN_INSET);
        let expanded_min = self.tasks.scroll.bounds().size.height.max(header_height);
        div()
            .when(changing, |d| {
                d.on_children_prepainted(|_, win, _| win.request_animation_frame())
            })
            .id(SharedString::from(format!("task-column:{id}")))
            .role(Role::Group)
            .aria_label(stage.label.clone())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(COLUMN_MIN))
            .when(openness == 1., |d| d.min_h_full())
            .when(changing, |d| {
                d.min_h(header_height + (expanded_min - header_height) * openness)
            })
            .rounded(px(12.))
            .bg(background)
            .p(px(COLUMN_INSET))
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
            .when(openness > 0. || changing, |d| {
                let content = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(4.))
                    .pt(px(4.))
                    .children(rows.into_iter().map(|task| self.task_card(task, stage, cx)));
                if !done {
                    return d.child(content);
                }
                let measured = self.tasks.done.body_height.clone();
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .min_w_0()
                        .when(changing, |d| {
                            d.h(measured.get() * openness).overflow_hidden()
                        })
                        .on_children_prepainted(move |children, _, _| {
                            if let Some(content) = children.first() {
                                measured.set(content.size.height);
                            }
                        })
                        .child(content),
                )
            })
    }
}

fn active_color(p: Palette) -> Hsla {
    // Default green and the completed state must remain distinguishable.
    if (p.accent.h - done_color(p).h).abs() < 0.10 {
        rgb(if p.ink.l > 0.5 { 0x7dbaff } else { 0x155fad }).into()
    } else {
        p.accent
    }
}

fn column_background(p: Palette, id: &str) -> Hsla {
    let (tint, solid_alpha, glass_alpha) = match id {
        "active" => (active_color(p), 0.14, 0.075),
        "done" => (done_color(p), 0.16, 0.085),
        _ => return p.panel,
    };
    if p.glass {
        // Compose a status tint over the translucent panel as one glass fill.
        let alpha = glass_alpha + p.panel.a * (1. - glass_alpha);
        p.panel
            .blend(tint.opacity(glass_alpha / alpha))
            .alpha(alpha)
    } else {
        p.panel.blend(tint.opacity(solid_alpha))
    }
}

pub(super) fn metadata(item: &Task<'_>, l: Language, p: Palette) -> Option<(String, Div)> {
    let (priority, description, indicator) = match string(item.topic, "priority") {
        "high" => (
            l.t("Высокий", "High"),
            l.t("Высокий приоритет", "High priority"),
            include_bytes!("../../art/ArrowUp.svg").as_slice(),
        ),
        "raised" => (
            l.t("Повышенный", "Elevated"),
            l.t("Повышенный приоритет", "Elevated priority"),
            include_bytes!("../../art/ChevronUp.svg").as_slice(),
        ),
        "low" => (
            l.t("Низкий", "Low"),
            l.t("Низкий приоритет", "Low priority"),
            include_bytes!("../../art/ChevronDown.svg").as_slice(),
        ),
        _ => ("", "", &[][..]),
    };
    let date = scheduled_label(item, true, l);
    if priority.is_empty() && date.is_none() {
        return None;
    }
    let full_date = date.as_ref().and_then(|_| scheduled_label(item, false, l));
    let description = [
        Some(description).filter(|s| !s.is_empty()),
        full_date.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let row = div()
        .flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(p.muted)
        .when(!priority.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .child(icon(indicator, 10.))
                    .child(div().truncate().child(priority)),
            )
        })
        .when_some(date, |d, date| {
            d.child(div().flex_1().min_w_0().truncate().child(date))
        });
    Some((description, row))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::Tasks;
    use std::{fs, time::Duration};

    #[::core::prelude::v1::test]
    fn task_view_preserves_legacy_choice_and_collapsed_state() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        fs::write(path.join(VIEW_FILE), br#""board""#)?;
        let mut tasks = Tasks::load(path);
        assert!(tasks.board && !tasks.done.collapsed());

        save_view(path, tasks.board, true)?;
        assert!(Tasks::load(path).done.collapsed());
        tasks = Tasks::load(path);
        tasks.set_view(path, false)?;
        let mut tasks = Tasks::load(path);
        assert!(!tasks.board && tasks.done.collapsed());
        tasks.set_view(path, true)?;
        let tasks = Tasks::load(path);
        assert!(tasks.board && tasks.done.collapsed());

        save_view(path, tasks.board, false)?;
        assert_eq!(fs::read(path.join(VIEW_FILE))?, br#""board""#);
        Ok(())
    }

    #[::core::prelude::v1::test]
    fn status_columns_keep_their_tint_in_both_materials() {
        for dark in [false, true] {
            let solid = Palette::new(dark);
            for p in [solid, solid.with_glass()] {
                let todo = column_background(p, "todo");
                let active = column_background(p, "active");
                let done = column_background(p, "done");
                assert_eq!(todo, p.panel);
                assert_ne!(active, done);
                for status in [active, done] {
                    let color = Rgba::from(status);
                    if status == done {
                        assert!(color.g > color.r && color.g > color.b);
                    } else {
                        assert!(color.b > color.r && color.b > color.g);
                    }
                    if p.glass {
                        assert!(status.a > todo.a && status.a < 1.);
                    } else {
                        assert_eq!(status.a, 1.);
                    }
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn done_column_reverses_at_the_current_height() {
        let mut done = DoneColumn::default();
        let start = Instant::now();
        done.toggle(start, false);
        assert_eq!(done.openness(start, false), 1.);
        let mid = start + Duration::from_millis(50);
        let value = done.openness(mid, false);
        assert!(value > 0. && value < 1.);
        done.toggle(mid, false);
        assert_eq!(done.openness(mid, false), value);
        assert!(done.openness(mid + Duration::from_millis(20), false) > value);
        done.toggle(mid + Duration::from_millis(30), true);
        assert_eq!(done.openness(mid + Duration::from_millis(30), false), 0.);
    }
}
