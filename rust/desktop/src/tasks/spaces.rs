//! A space is a named view over existing tags, never another copy of a task.
mod edit;

use super::{
    Resona, Tasks,
    model::{strings, tags},
};
use crate::{
    Page,
    objects::picker::{Menu, OptionIcon, OptionRow, Picker},
    settings::ACTION_HEIGHT,
    style::icon,
};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cell::OnceCell,
    collections::HashSet,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Space {
    name: String,
    tags: Vec<String>,
}

impl Space {
    fn new(name: &str, values: &str) -> Option<Self> {
        let name = name.trim();
        let mut selected = tags(values);
        if selected.is_empty() {
            selected = tags(name);
        }
        if name.is_empty()
            || name.chars().any(char::is_control)
            || name.encode_utf16().count() > 48
            || selected.is_empty()
            || selected.len() > 24
            || selected
                .iter()
                .any(|tag| tag.encode_utf16().count() > 48 || tag.chars().any(char::is_control))
        {
            return None;
        }
        Some(Self {
            name: name.into(),
            tags: selected,
        })
    }
}

fn decode(settings: &Value) -> Vec<Space> {
    settings["taskSpaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item["name"].as_str()?;
            let values = strings(item, "tags").collect::<Vec<_>>().join(", ");
            (!values.is_empty())
                .then(|| Space::new(name, &values))
                .flatten()
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Spaces {
    list: Vec<Space>,
    // Zero is always the unfiltered view. A new session starts there.
    selected: usize,
    menu: OnceCell<Picker>,
    tab_focus: OnceCell<FocusHandle>,
    swipe: Swipe,
    draft: Option<edit::Draft>,
}

#[derive(Default)]
struct Swipe {
    last: Option<Instant>,
    distance: f32,
    switched: bool,
}

impl Swipe {
    fn update(&mut self, phase: TouchPhase, dx: f32, dy: f32, now: Instant) -> Option<bool> {
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            *self = Self::default();
            return None;
        }
        if phase == TouchPhase::Started
            || self
                .last
                .is_none_or(|last| now.saturating_duration_since(last) > Duration::from_millis(220))
        {
            self.distance = 0.;
            self.switched = false;
        }
        self.last = Some(now);
        if self.switched || dx.abs() <= dy.abs() {
            return None;
        }
        self.distance += dx;
        if self.distance.abs() < 36. {
            return None;
        }
        self.switched = true;
        Some(self.distance < 0.)
    }
}

impl Tasks {
    pub(crate) fn with_spaces(mut self, prefs: &Value) -> Self {
        self.spaces.list = decode(prefs);
        self
    }
}

impl Spaces {
    fn active(&self) -> Option<&Space> {
        self.selected.checked_sub(1).and_then(|i| self.list.get(i))
    }

    pub(super) fn tags(&self) -> &[String] {
        self.active().map_or(&[], |space| space.tags.as_slice())
    }

    pub(super) fn editing(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn keys(&self) -> HashSet<String> {
        self.tags().iter().map(|name| name.to_lowercase()).collect()
    }
}

pub(super) fn matches(topic: &Value, keys: &HashSet<String>) -> bool {
    keys.is_empty()
        || strings(topic, "tags").any(|tag| {
            let name = tags(tag);
            name.iter().any(|name| keys.contains(&name.to_lowercase()))
        })
}

impl Resona {
    pub(crate) fn navigate_space_menu(
        &mut self,
        forward: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.page == Page::Tasks
            && self.current.is_none()
            && self
                .tasks
                .spaces
                .menu
                .get_mut()
                .is_some_and(|menu| menu.handle_navigation(forward, win, cx))
    }

    pub(crate) fn active_task_space(&self) -> Option<&str> {
        self.task_space_context().first().map(String::as_str)
    }

    pub(crate) fn task_space_context(&self) -> &[String] {
        if self.page != Page::Tasks
            || self.current.is_some()
            || self.profile.library.settings()["showTasks"] == false
        {
            return &[];
        }
        self.tasks.spaces.tags()
    }

    pub(super) fn new_task_tags(&self) -> Vec<String> {
        self.active_task_space()
            .map_or_else(Vec::new, |name| vec![name.to_owned()])
    }

    // Take one snapshot when opening an editor. Keystrokes and animation frames
    // must not scan the library for tag suggestions.
    pub(crate) fn known_space_tags(&self) -> Vec<String> {
        let lib = &self.profile.library;
        let mut names = self.space_event_tags();
        if lib.settings()["showTasks"] == false {
            return names;
        }
        names.extend(
            self.tasks
                .spaces
                .list
                .iter()
                .flat_map(|s| s.tags.iter().cloned()),
        );
        for entry in lib.entries() {
            if entry.extra.get("deleted") == Some(&Value::Bool(true)) {
                continue;
            }
            for topic in entry.objects.iter().filter(|v| v["type"] == "task") {
                names.extend(strings(topic, "tags").flat_map(tags));
            }
        }
        names.sort_by_cached_key(|s| s.to_lowercase());
        names.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
        names
    }

    fn select_space(&mut self, index: usize, cx: &mut Context<Self>) {
        if index > self.tasks.spaces.list.len() || index == self.tasks.spaces.selected {
            return;
        }
        self.tasks.spaces.selected = index;
        self.tasks.filters = Default::default();
        self.tasks.scroll = ScrollHandle::new();
        if let Some(menu) = self.tasks.spaces.menu.get_mut() {
            menu.dismiss();
        }
        cx.notify();
    }

    pub(in crate::tasks) fn known_tag_picker(
        &self,
        id: &'static str,
        field: &Entity<crate::editor::Editor>,
        options: &[String],
        picker: &Picker,
        state: impl Fn(&mut Self) -> Option<&mut Picker> + Copy + 'static,
        input: impl Fn(&Self) -> Option<&Entity<crate::editor::Editor>> + Copy + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let selected = tags(field.read(cx).value());
        let label = self.lang.t("Выбрать теги", "Choose tags");
        picker
            .render(
                p.button(SharedString::from(format!("{id}-trigger")), label)
                    .size(px(ACTION_HEIGHT))
                    .tooltip(crate::appearance::hint(label, p))
                    .child(
                        icon(include_bytes!("../../art/ChevronDown.svg"), 14.).text_color(p.muted),
                    ),
                Menu {
                    id,
                    label,
                    height: px(ACTION_HEIGHT),
                    multiple: true,
                    rows: options
                        .iter()
                        .map(|name| OptionRow {
                            key: name.clone(),
                            label: name.clone(),
                            glyph: Some(OptionIcon::new(
                                (include_bytes!("Hash.svg"), p.muted),
                                15.,
                            )),
                            selected: selected
                                .iter()
                                .any(|v| v.to_lowercase() == name.to_lowercase()),
                        })
                        .collect(),
                },
                self,
                cx,
                state,
                move |app, key, _, cx| {
                    if let Some(field) = input(app) {
                        let mut values = tags(field.read(cx).value());
                        if let Some(index) = values
                            .iter()
                            .position(|v| v.to_lowercase() == key.to_lowercase())
                        {
                            values.remove(index);
                        } else {
                            values.push(key.to_owned());
                        }
                        field.update(cx, |field, cx| field.set_value(values.join(", "), cx));
                    }
                },
            )
            .w(px(ACTION_HEIGHT))
            .flex_none()
    }

    pub(crate) fn task_space_tabs(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let state = &self.tasks.spaces;
        let active = state.selected;
        let count = state.list.len();
        let label = l.t("Пространства", "Spaces");
        let all = l.t("Все", "All");
        let width = f32::from(self.main_width());
        // Leave drag room and native window controls on both platforms.
        let room = (width - if cfg!(windows) { 314. } else { 270. }).max(72.);
        let slots = (((room - 48.) / 82.).floor() as usize)
            .clamp(1, 5)
            .min(count + 1);
        let visible = tab_window(count, active, slots);
        let selected = visible.iter().position(|&i| i == active).unwrap_or(0);
        let title = |i: usize| {
            if i == 0 {
                all
            } else {
                state.list[i - 1].name.as_str()
            }
        };
        let menu = state.menu.get_or_init(|| Picker::new(cx));
        let mut rows = Vec::new();
        if count > 0 {
            for i in 0..=count {
                rows.push(OptionRow {
                    key: i.to_string(),
                    label: title(i).to_owned(),
                    selected: i == active,
                    glyph: None,
                });
            }
        }
        let mut command = |key: &str, text: &str, glyph: &'static [u8]| {
            rows.push(OptionRow {
                key: key.into(),
                label: text.into(),
                selected: false,
                glyph: Some(OptionIcon::new((glyph, p.muted), 15.)),
            });
        };
        let writable = self.profile.library.is_writable();
        if writable {
            command(
                "new",
                l.t("Новое пространство", "New space"),
                include_bytes!("../../art/Plus.svg"),
            );
            if active > 0 {
                command(
                    "edit",
                    l.t("Изменить пространство", "Edit space"),
                    include_bytes!("../../art/Pencil.svg"),
                );
            }
            if self.visible_pages().contains(&Page::Calendar) {
                command(
                    "event",
                    l.t("Добавить событие", "Add event"),
                    include_bytes!("../../art/CalendarPlus.svg"),
                );
            }
        }
        if rows.is_empty() {
            return div();
        }
        let trigger = p
            .button("task-space-menu", label)
            .h(px(ACTION_HEIGHT))
            .flex_none()
            .text_color(p.muted)
            .when(count == 0, |d| {
                d.px(px(8.))
                    .when(room >= 140., |b| b.child(label))
                    .child(icon(include_bytes!("../../art/ChevronDown.svg"), 14.))
            })
            .when(count != 0, |d| {
                d.w(px(ACTION_HEIGHT))
                    .child(icon(include_bytes!("../../art/Ellipsis.svg"), 16.))
            })
            .tooltip(crate::appearance::hint(label, p));
        let chooser = menu.render(
            trigger,
            Menu {
                id: "task-space-choices",
                label,
                height: px(ACTION_HEIGHT),
                multiple: false,
                rows,
            },
            self,
            cx,
            |app| app.tasks.spaces.menu.get_mut(),
            |app, key, win, cx| match key {
                "new" => app.edit_space(false, win, cx),
                "edit" => app.edit_space(true, win, cx),
                "event" => app.new_space_event(win, cx),
                _ => {
                    if let Ok(index) = key.parse::<usize>() {
                        app.select_space(index, cx);
                    }
                }
            },
        );
        let mut strip = div().ml(px(6.)).flex().items_center().min_w_0().gap(px(4.));
        if count > 0 {
            let focus = state
                .tab_focus
                .get_or_init(|| cx.focus_handle().tab_index(0).tab_stop(true));
            let w = (room - 44.).min(102. * slots as f32 + 6.);
            let tabs = p
                .segments("task-space-switch", slots, selected, 8.)
                .id("task-spaces")
                .role(Role::TabList)
                .aria_label(label)
                .w(px(w))
                .flex_none()
                .on_key_down(cx.listener(move |app, event: &KeyDownEvent, win, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    let next = match key.key.as_str() {
                        "left" => active.saturating_sub(1),
                        "right" => (active + 1).min(count),
                        "home" => 0,
                        "end" => count,
                        _ => return,
                    };
                    app.select_space(next, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }))
                .on_scroll(cx.listener(move |app, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(40.));
                    let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
                    if let Some(forward) =
                        app.tasks
                            .spaces
                            .swipe
                            .update(event.touch_phase, dx, dy, Instant::now())
                    {
                        let current = app.tasks.spaces.selected;
                        let next = if forward {
                            (current + 1).min(count)
                        } else {
                            current.saturating_sub(1)
                        };
                        if current != next {
                            app.select_space(next, cx);
                        }
                    }
                    if dx.abs() > dy.abs() {
                        cx.stop_propagation();
                    }
                }))
                .children(visible.into_iter().map(|i| {
                    let name = title(i).to_owned();
                    let hint = if i == 0 {
                        name.clone()
                    } else {
                        format!("{} · #{}", name, state.list[i - 1].tags.join(", #"))
                    };
                    p.control(("task-space", i), name.clone())
                        .role(Role::Tab)
                        .aria_selected(i == active)
                        .flex_1()
                        .min_w_0()
                        .h(px(28.))
                        .px(px(6.))
                        .tab_stop(i == active)
                        .when(i == active, |b| b.track_focus(focus))
                        .text_color(if i == active { p.ink } else { p.muted })
                        .hover(|s| s.text_color(p.ink))
                        .focus_visible(|s| s.text_color(p.accent).underline())
                        .child(div().truncate().min_w_0().child(name))
                        .tooltip(crate::appearance::hint(hint, p))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.select_space(i, cx);
                            if let Some(focus) = app.tasks.spaces.tab_focus.get() {
                                focus.focus(win, cx);
                            }
                        }))
                }));
            strip = strip.child(tabs);
        }
        strip.child(chooser.flex_none())
    }
}

fn tab_window(count: usize, active: usize, slots: usize) -> Vec<usize> {
    let slots = slots.clamp(1, count + 1);
    if slots == 1 {
        return vec![active];
    }
    let from = active.saturating_sub(slots - 2).clamp(1, count + 2 - slots);
    std::iter::once(0).chain(from..from + slots - 1).collect()
}

#[cfg(test)]
mod tests {
    use super::{Space, Spaces, Swipe, decode, matches, tab_window};
    use gpui::TouchPhase;
    use serde_json::json;
    use std::time::{Duration, Instant};

    #[test]
    fn union_accepts_either_tag_once_and_all_restores_untagged_tasks() {
        let settings = json!({"taskSpaces":[
            {"name":"Семья","tags":["Дом", "дом", "Дети"]},
            {"name":"Работа","tags":["Работа"]}]});
        let mut spaces = Spaces {
            list: decode(&settings),
            selected: 1,
            ..Default::default()
        };
        let tasks = [
            json!({"tags":["дом"]}),
            json!({"tags":["＃ДЕТИ", "дом"]}),
            json!({"tags":["Дети","Работа"]}),
            json!({}),
        ];
        assert_eq!(spaces.tags(), &["Дом", "Дети"]);
        assert_eq!(
            tasks.iter().filter(|v| matches(v, &spaces.keys())).count(),
            3
        );
        spaces.selected = 2;
        assert_eq!(
            tasks.iter().filter(|v| matches(v, &spaces.keys())).count(),
            1
        );
        spaces.selected = 0;
        assert!(tasks.iter().all(|v| matches(v, &spaces.keys())));
        assert_eq!(Space::new("Работа", "").unwrap().tags, ["Работа"]);
        assert!(Space::new("Work", &"X".repeat(49)).is_none());
    }

    #[test]
    fn active_tab_is_visible_at_every_width_and_all_is_reachable() {
        for count in 0..=40 {
            for active in 0..=count {
                for slots in 1..=5 {
                    let tabs = tab_window(count, active, slots);
                    assert!(tabs.contains(&active));
                    assert!(tabs.iter().all(|&i| i <= count));
                    assert!(tabs.windows(2).all(|pair| pair[0] < pair[1]));
                    assert!(slots == 1 || tabs[0] == 0);
                    assert_eq!(tabs.len(), slots.min(count + 1));
                }
            }
        }
    }

    #[test]
    fn horizontal_swipe_uses_one_step_and_ignores_vertical_motion() {
        let t = Instant::now();
        let mut swipe = Swipe::default();
        assert_eq!(swipe.update(TouchPhase::Started, -19., 0., t), None);
        assert_eq!(swipe.update(TouchPhase::Moved, -60., 70., t), None);
        assert_eq!(swipe.update(TouchPhase::Moved, -19., 0., t), Some(true));
        assert_eq!(swipe.update(TouchPhase::Moved, -80., 0., t), None);
        assert_eq!(swipe.update(TouchPhase::Ended, 0., 0., t), None);
        assert_eq!(swipe.update(TouchPhase::Moved, 50., 0., t), Some(false));
        assert_eq!(
            swipe.update(TouchPhase::Moved, 50., 0., t + Duration::from_secs(1)),
            Some(false)
        );
    }
}
