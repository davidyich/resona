use super::{Form, optional, string, strings, tags};
use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    objects::form::Relations,
    picker::{ExitRows, Panel},
    scrollbar::Scrollbar,
    settings::ACTION_HEIGHT,
    style::icon,
};
use gpui::{prelude::*, *};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use resona_library::{Library, normalize_topic_text as normalize, objects::topic_key};
use serde_json::{Value, json};
use std::{collections::HashSet, ops::Range};
use unicode_normalization::char::is_combining_mark;

const NAME_LIMIT: usize = 120;

pub(super) struct Assignee {
    pub(super) name: String,
    pub(super) text: Option<Entity<Editor>>,
    person: Option<AssignedPerson>,
    initial_name: String,
    initial_person: Option<AssignedPerson>,
    leading: Option<String>,
    trigger: FocusHandle,
    picker: Option<Search>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssignedPerson {
    id: String,
    // The picker may add an outgoing relation. Only that relation belongs
    // to the assignment and may be dropped when the assignee changes.
    auto_related: bool,
    from_mention: bool,
}

struct Search {
    input: Entity<Editor>,
    active: usize,
    scroll: ScrollHandle,
    bar: Scrollbar,
}

#[derive(Clone)]
enum Choice {
    Person { id: String, name: String },
    Create(String),
    Clear,
}

fn people(lib: &Library) -> impl Iterator<Item = &Value> {
    lib.entries()
        .into_iter()
        .filter(|e| {
            e.status == "ready"
                && e.kind != "dictation"
                && e.extra.get("deleted") != Some(&Value::Bool(true))
        })
        .flat_map(|e| &e.objects)
        .filter(|v| v["type"] == "person" && !string(v, "title").trim().is_empty())
}

fn people_enabled(lib: &Library) -> bool {
    lib.settings()["showObjects"] == true
}

fn name_matches(person: &Value, query: &str) -> bool {
    std::iter::once(string(person, "title"))
        .chain(strings(person, "aliases"))
        .any(|name| normalize(name) == query)
}

fn stored_name(text: &str) -> String {
    let mut units = 0;
    text.trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= NAME_LIMIT
        })
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn markdown(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    )
}

// A person chip at the start is an assignment shortcut. Other mentions
// remain description links, including links inside quotes, lists and code.
fn leading_mention(text: &str) -> Option<&str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let start = text.len() - text.trim_start().len();
    if !text[start..].starts_with("[@") {
        return None;
    }
    for (event, span) in markdown(text).into_offset_iter() {
        if let Event::Start(Tag::Link { dest_url, .. }) = event
            && span.start == start
            && let Some(id) = dest_url.strip_prefix("#resona-object-")
            && !id.is_empty()
        {
            // The editor writes an inline destination.
            let (_, target) = text[span].rsplit_once("](#resona-object-")?;
            let target = target.strip_suffix(')')?;
            return (target == id).then_some(target);
        }
    }
    None
}

pub(super) fn description_tags(text: &str) -> impl Iterator<Item = &str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // These contexts can contain a literal '#', but are not prose tags.
    let mut ignored = 0;
    let mut spans = Vec::<Range<usize>>::new();
    for (event, range) in markdown(text).into_offset_iter() {
        match event {
            Event::Start(
                Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Link { .. } | Tag::Image { .. },
            ) => {
                ignored += 1;
            }
            Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Link | TagEnd::Image) => {
                ignored -= 1;
            }
            Event::Text(_) if ignored == 0 => {
                if let Some(last) = spans.last_mut().filter(|last| last.end == range.start) {
                    last.end = range.end;
                } else {
                    spans.push(range);
                }
            }
            _ => {}
        }
    }
    spans.into_iter().flat_map(move |span| {
        text[span.clone()]
            .match_indices('#')
            .filter_map(move |(offset, _)| {
                let hash = span.start + offset;
                let before = &text[..hash];
                if before.chars().next_back().is_some_and(|c| {
                    !c.is_whitespace()
                        && !matches!(c, '(' | '[' | '{' | '"' | '\'' | '«')
                        && !(hash == span.start && matches!(c, '*' | '_' | '~'))
                }) || before.split_whitespace().next_back().is_some_and(|word| {
                    !before.ends_with(char::is_whitespace) && word.contains("://")
                }) {
                    return None;
                }
                let tail = &text[hash + 1..span.end];
                if !tail.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                    return None;
                }
                let end = tail
                    .find(|c: char| {
                        !c.is_alphanumeric() && !is_combining_mark(c) && !matches!(c, '_' | '-')
                    })
                    .unwrap_or(tail.len());
                Some(&tail[..end])
            })
    })
}

pub(super) fn task_tags(explicit: &str, description: &str) -> Vec<String> {
    // Reuse the task field's NFKC folding, display order and case-insensitive
    // deduplication for both sources.
    let combined = std::iter::once(explicit)
        .chain(description_tags(description))
        .collect::<Vec<_>>()
        .join("\n");
    tags(&combined)
}

impl Assignee {
    pub(super) fn new(
        original: &Value,
        lib: &Library,
        label: &'static str,
        win: &Window,
        cx: &mut Context<Resona>,
    ) -> Self {
        let legacy = string(original, "assignee");
        let explicit = string(original, "assigneeId");
        let leading = leading_mention(string(original, "description")).map(str::to_owned);
        let related: HashSet<_> = strings(original, "related").collect();
        let (person, name) = if explicit.is_empty() {
            let person = (people_enabled(lib) && !legacy.trim().is_empty() && !related.is_empty())
                .then(|| {
                    matching_person(
                        people(lib),
                        &related,
                        &normalize(legacy),
                        leading.as_deref(),
                    )
                })
                .flatten()
                .map(|id| AssignedPerson {
                    id,
                    auto_related: false,
                    from_mention: false,
                });
            (person, legacy.to_owned())
        } else {
            let person = AssignedPerson {
                id: explicit.to_owned(),
                auto_related: original["assigneeAutoRelated"] == true,
                from_mention: original["assigneeFromMention"] == true,
            };
            let name = if !people_enabled(lib) {
                legacy.to_owned()
            } else if related.contains(explicit) {
                people(lib)
                    .find(|v| v["id"] == explicit)
                    .map_or_else(|| legacy.to_owned(), |v| stored_name(string(v, "title")))
            } else {
                String::new()
            };
            (Some(person), name)
        };
        let initial_person = person
            .as_ref()
            .filter(|person| related.contains(person.id.as_str()))
            .cloned();
        Self {
            // Keep the plain text field available in libraries without people.
            // A linked assignee stays intact until its object is visible again.
            text: (!people_enabled(lib) && explicit.is_empty())
                .then(|| super::input(cx, win, name.clone(), label, false)),
            initial_name: name.clone(),
            initial_person,
            name,
            person,
            leading,
            trigger: cx.focus_handle().tab_index(0).tab_stop(true),
            picker: None,
        }
    }

    pub(super) fn name<'a>(&'a self, relations: &Relations) -> &'a str {
        if self.person.is_some() && self.active_person(relations).is_none() {
            ""
        } else {
            &self.name
        }
    }

    pub(super) fn valid(&self, relations: &Relations) -> bool {
        self.name(relations).trim().encode_utf16().count() <= NAME_LIMIT
    }

    fn active_person(&self, relations: &Relations) -> Option<&AssignedPerson> {
        self.person
            .as_ref()
            .filter(|person| relations.related.contains(&person.id))
    }

    pub(super) fn dirty(&self, relations: &Relations) -> bool {
        self.name(relations) != self.initial_name.as_str()
            || self.active_person(relations) != self.initial_person.as_ref()
    }

    pub(super) fn write(&self, topic: &mut Value, relations: &Relations) {
        optional(topic, "assignee", self.name(relations));
        let object = topic.as_object_mut().unwrap();
        for field in ["assigneeId", "assigneeAutoRelated", "assigneeFromMention"] {
            object.remove(field);
        }
        if let Some(person) = self.active_person(relations) {
            object.insert("assigneeId".to_owned(), json!(person.id));
            if person.auto_related {
                object.insert("assigneeAutoRelated".to_owned(), Value::Bool(true));
            }
            if person.from_mention {
                object.insert("assigneeFromMention".to_owned(), Value::Bool(true));
            }
        }
    }

    fn set(
        &mut self,
        choice: Option<(String, String)>,
        from_mention: bool,
        relations: &mut Relations,
        lib: &Library,
    ) {
        let next = choice.as_ref().map(|(id, _)| id);
        let previous = self.person.take();
        if let Some(previous) = &previous
            && previous.auto_related
            && Some(&previous.id) != next
        {
            relations.related.retain(|id| *id != previous.id);
        }
        if let Some((id, name)) = choice {
            if !relations.unlinked.is_empty() {
                let key = people(lib).find(|v| v["id"] == id.as_str()).map(topic_key);
                let grouped: HashSet<_> = key
                    .map(|key| {
                        people(lib)
                            .filter(|v| topic_key(v) == key)
                            .map(|v| string(v, "id"))
                            .collect()
                    })
                    .unwrap_or_default();
                relations.unlinked.retain(|pair| {
                    pair.target_id != id && !grouped.contains(pair.target_id.as_str())
                });
            }
            let added = !relations.related.contains(&id);
            if added {
                relations.related.push(id.clone());
            }
            let auto_related =
                added || previous.is_some_and(|old| old.id == id && old.auto_related);
            self.person = Some(AssignedPerson {
                id,
                auto_related,
                from_mention,
            });
            self.name = name;
        } else {
            self.name.clear();
        }
    }

    pub(super) fn description_changed(
        &mut self,
        text: &str,
        lib: &Library,
        relations: &mut Relations,
    ) {
        let leading = leading_mention(text).map(str::to_owned);
        if self.leading == leading {
            return;
        }
        self.leading = leading;
        if !people_enabled(lib) {
            return;
        }
        let choice = self.leading.as_ref().and_then(|id| {
            people(lib)
                .find(|v| v["id"] == id.as_str())
                .map(|v| (id.clone(), stored_name(string(v, "title"))))
        });
        let via_mention = choice.is_some();
        if via_mention
            || self
                .active_person(relations)
                .is_some_and(|person| person.from_mention)
        {
            self.set(choice, via_mention, relations, lib);
        }
    }

    fn choices(&self, lib: &Library, relations: &Relations, query: &str) -> Vec<Choice> {
        if !people_enabled(lib) {
            return Vec::new();
        }
        let needle = normalize(query);
        let mut seen = HashSet::new();
        let mut exact = false;
        let mut matches: Vec<_> = people(lib)
            .chain(relations.created.iter().filter(|v| v["type"] == "person"))
            .filter_map(|v| {
                let id = string(v, "id");
                if id.is_empty() || !seen.insert(id) {
                    return None;
                }
                exact |= name_matches(v, &needle);
                let name = string(v, "title");
                (normalize(name).contains(&needle)
                    || strings(v, "aliases").any(|alias| normalize(alias).contains(&needle)))
                .then_some((id, name))
            })
            .collect();
        matches.sort_by_cached_key(|(_, name)| normalize(name));
        matches.truncate(40);
        let mut choices: Vec<_> = matches
            .into_iter()
            .map(|(id, name)| Choice::Person {
                id: id.into(),
                name: name.into(),
            })
            .collect();
        if !exact && !needle.is_empty() && query.encode_utf16().count() <= NAME_LIMIT {
            choices.insert(0, Choice::Create(query.into()));
        }
        if needle.is_empty() && !self.name(relations).is_empty() {
            choices.push(Choice::Clear);
        }
        choices
    }
}

fn matching_person<'a>(
    people: impl Iterator<Item = &'a Value>,
    related: &HashSet<&str>,
    needle: &str,
    leading: Option<&str>,
) -> Option<String> {
    let mut matched = None;
    let mut ambiguous = false;
    for person in people {
        let id = string(person, "id");
        if !related.contains(id)
            || !(name_matches(person, needle)
                || normalize(&stored_name(string(person, "title"))) == needle)
        {
            continue;
        }
        // A leading mention identifies the chosen occurrence if legacy names
        // and aliases are shared by multiple people.
        if leading == Some(id) {
            return Some(id.to_owned());
        }
        ambiguous |= matched.is_some_and(|previous| previous != id);
        matched = Some(id);
    }
    matched.filter(|_| !ambiguous).map(str::to_owned)
}

impl Resona {
    fn open_task_assignee(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.close_task_assignee(win, cx) || !people_enabled(&self.profile.library) {
            return;
        }
        let Some(form) = self.tasks.editor.as_mut().filter(|form| !form.remove) else {
            return;
        };
        form.picker = None;
        form.when.dismiss();
        form.relations.kind_picker.dismiss();
        let label = self
            .lang
            .t("Найти или создать человека", "Find or create a person");
        let input = cx.new(|cx| Editor::new(String::new(), label.into(), false, cx).label(label));
        cx.subscribe_in(&input, win, |app, input, event, win, cx| {
            let Some(search) = app
                .tasks
                .editor
                .as_mut()
                .and_then(|form| form.assignee.picker.as_mut())
                .filter(|search| search.input == *input)
            else {
                return;
            };
            match event {
                EditorEvent::Change => {
                    search.active = 0;
                    search.scroll.set_offset(Point::default());
                    cx.notify();
                }
                EditorEvent::Escape => {
                    app.close_task_assignee(win, cx);
                }
                EditorEvent::Submit => app.submit_task_assignee(win, cx),
            }
        })
        .detach();
        input.focus_handle(cx).focus(win, cx);
        form.assignee.picker = Some(Search {
            input,
            active: 0,
            scroll: ScrollHandle::new(),
            bar: Scrollbar::default(),
        });
        cx.notify();
    }

    pub(super) fn close_task_assignee(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(form) = self.tasks.editor.as_mut() else {
            return false;
        };
        if form.assignee.picker.take().is_none() {
            return false;
        }
        form.assignee.trigger.focus(win, cx);
        cx.notify();
        true
    }

    pub(crate) fn task_assignee_relation_removed(
        &mut self,
        ids: &HashSet<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.tasks.editor.as_mut() else {
            return;
        };
        if form
            .assignee
            .person
            .as_ref()
            .is_some_and(|person| ids.contains(&person.id))
        {
            form.assignee.person = None;
            form.assignee.name.clear();
            form.assignee.leading =
                leading_mention(form.description.read(cx).value()).map(str::to_owned);
            cx.notify();
        }
    }

    fn submit_task_assignee(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.tasks.editor.as_ref() else {
            return;
        };
        let Some(search) = form.assignee.picker.as_ref() else {
            return;
        };
        let choices = form.assignee.choices(
            &self.profile.library,
            &form.relations,
            search.input.read(cx).value().trim(),
        );
        if let Some(choice) = choices.get(search.active.min(choices.len().saturating_sub(1))) {
            self.choose_task_assignee(choice, win, cx);
        }
    }

    fn choose_task_assignee(&mut self, choice: &Choice, win: &mut Window, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        if !people_enabled(lib) {
            self.close_task_assignee(win, cx);
            return;
        }
        let Some(form) = self
            .tasks
            .editor
            .as_mut()
            .filter(|form| form.assignee.picker.is_some())
        else {
            return;
        };
        let next = match choice {
            Choice::Person { id, .. } => {
                let Some(person) = people(lib)
                    .chain(
                        form.relations
                            .created
                            .iter()
                            .filter(|v| v["type"] == "person"),
                    )
                    .find(|v| v["id"] == id.as_str())
                else {
                    cx.notify();
                    return;
                };
                Some((id.clone(), stored_name(string(person, "title"))))
            }
            Choice::Create(name) => {
                let needle = normalize(name);
                if people(lib)
                    .chain(
                        form.relations
                            .created
                            .iter()
                            .filter(|v| v["type"] == "person"),
                    )
                    .any(|v| name_matches(v, &needle))
                {
                    cx.notify();
                    return;
                }
                let id = uuid::Uuid::new_v4().to_string();
                form.relations.created.push(json!({
                    "id": id, "type": "person", "title": name, "at": 0, "origin": "manual"
                }));
                Some((id, name.clone()))
            }
            Choice::Clear => None,
        };
        form.assignee.set(next, false, &mut form.relations, lib);
        form.error = None;
        self.close_task_assignee(win, cx);
    }

    pub(super) fn task_assignee(&self, form: &Form, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let label = l.t("Ответственный", "Assignee");
        if let Some(text) = &form.assignee.text {
            return self.setting_field(
                div()
                    .flex()
                    .items_center()
                    .h(px(ACTION_HEIGHT))
                    .w_full()
                    .min_w_0()
                    .rounded(px(9.))
                    .px(px(10.))
                    .gap(px(7.))
                    .child(
                        icon(include_bytes!("../UserRound.svg"), 14.)
                            .flex_none()
                            .text_color(p.muted),
                    )
                    .child(div().min_w_0().flex_1().h_full().child(text.clone())),
            );
        }
        let enabled = people_enabled(&self.profile.library);
        let name = form.assignee.name(&form.relations);
        let value = if name.is_empty() { label } else { name };
        let open = form.assignee.picker.as_ref();
        let trigger = self
            .setting_field(
                p.control("task-assignee", label)
                    .track_focus(&form.assignee.trigger)
                    .role(Role::ComboBox)
                    .aria_value(value.to_owned())
                    .aria_expanded(open.is_some())
                    .w_full()
                    .h_full()
                    .min_w_0()
                    .px(px(10.))
                    .child(
                        icon(include_bytes!("../UserRound.svg"), 14.)
                            .flex_none()
                            .text_color(p.muted),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(value.to_owned()))
                    .when(enabled, |d| {
                        d.child(
                            icon(include_bytes!("../../../art/ChevronDown.svg"), 14.)
                                .flex_none()
                                .text_color(p.muted),
                        )
                    }),
            )
            .when(!enabled, |d| {
                d.role(Role::Label)
                    .tab_stop(false)
                    .cursor_default()
                    .tooltip(crate::appearance::hint(
                        l.t(
                            "Для смены ответственного включите расширенные объекты.",
                            "Enable advanced objects to change the assignee.",
                        ),
                        p,
                    ))
            })
            .when(enabled, |d| d.hover(|style| style.bg(p.field_hover())))
            .when(open.is_some(), |el| el.bg(p.field_hover()))
            .on_click(cx.listener(|app, _, win, cx| app.open_task_assignee(win, cx)))
            .on_key_down(cx.listener(|app, ev: &KeyDownEvent, win, cx| {
                if people_enabled(&app.profile.library)
                    && !ev.keystroke.modifiers.modified()
                    && matches!(ev.keystroke.key.as_str(), "up" | "down")
                {
                    app.open_task_assignee(win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .when_some(open, |trigger, search| {
                let scroll = search.scroll.clone();
                trigger.on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, win, cx| {
                    if !scroll.bounds().contains(&ev.position) {
                        app.close_task_assignee(win, cx);
                    }
                }))
            });
        let field = self.appearance.observe(
            "task-assignee",
            div()
                .relative()
                .flex_none()
                .w_full()
                .min_w_0()
                .h(px(ACTION_HEIGHT))
                .child(trigger),
        );
        let Some(search) = open else { return field };
        let query = search.input.read(cx).value().trim();
        let choices = form
            .assignee
            .choices(&self.profile.library, &form.relations, query);
        let count = choices.len();
        let active = search.active.min(count.saturating_sub(1));
        let mut input = self.setting_field(
            div()
                .flex()
                .flex_none()
                .h(px(ACTION_HEIGHT))
                .items_center()
                .gap(px(7.))
                .px(px(8.))
                .rounded(px(9.)),
        );
        let input_style = input.style().clone();
        let input_face = move |input: Div| {
            input.child(
                icon(include_bytes!("../../../art/Search.svg"), 14.)
                    .flex_none()
                    .text_color(p.muted),
            )
        };
        let query_label = l.t("Найти или создать человека", "Find or create a person");
        let search_text = search.input.read(cx).value();
        let (exit_text, exit_ink) = if search_text.is_empty() {
            (query_label.to_owned(), p.muted)
        } else {
            (search_text.to_owned(), p.ink)
        };
        let mut exit = ExitRows::default();
        let rows = choices.iter().enumerate().map(|(i, choice)| {
            let (glyph, name) = match choice {
                Choice::Person { name, .. } => {
                    (include_bytes!("../UserRound.svg").as_slice(), name.clone())
                }
                Choice::Create(name) => (
                    include_bytes!("../../../art/Plus.svg").as_slice(),
                    format!("{} «{name}»", l.t("Создать", "Create")),
                ),
                Choice::Clear => (
                    include_bytes!("../../../art/X.svg").as_slice(),
                    l.t("Снять назначение", "Clear assignee").to_owned(),
                ),
            };
            let selected = match choice {
                Choice::Person { id, .. } => form
                    .assignee
                    .active_person(&form.relations)
                    .is_some_and(|person| person.id == *id),
                _ => false,
            };
            let choice = choice.clone();
            p.menu_item(("task-assignee-option", i), name.clone())
                .role(Role::ListBoxOption)
                .aria_selected(selected)
                .tab_stop(false)
                .h(px(ACTION_HEIGHT))
                .flex_none()
                .min_w_0()
                .px(px(8.))
                .justify_start()
                .when(i == active, |row| {
                    row.aria_active_descendant().bg(p.menu_hover())
                })
                .on_mouse_down(MouseButton::Left, |_, win, cx| {
                    win.prevent_default();
                    cx.stop_propagation();
                })
                .map(|row| {
                    exit.row(row, move |row| {
                        row.child(icon(glyph, 14.).flex_none().text_color(p.muted))
                            .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                            .when(selected, |row| {
                                row.child(
                                    icon(include_bytes!("../../../art/Check.svg"), 14.)
                                        .flex_none()
                                        .text_color(p.ink),
                                )
                            })
                    })
                })
                .on_click(
                    cx.listener(move |app, _, win, cx| app.choose_task_assignee(&choice, win, cx)),
                )
        });
        let empty = choices.is_empty();
        let empty_row = move |panel: Stateful<Div>| {
            panel.when(empty, |panel| {
                panel.child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .py(px(6.))
                        .text_color(p.muted)
                        .child(l.t("Нет подходящих людей", "No matching people")),
                )
            })
        };
        let panel = div()
            .id("task-assignee-options")
            .role(Role::ListBox)
            .aria_label(label)
            .occlude()
            .w(px(272.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(13.))
            .p(px(4.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                let Some(search) = app
                    .tasks
                    .editor
                    .as_mut()
                    .and_then(|form| form.assignee.picker.as_mut())
                else {
                    return;
                };
                if ev.keystroke.modifiers.modified()
                    || search.input.read(cx).mention_caret().is_none()
                {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "up" | "down" if count > 0 => {
                        let step = if ev.keystroke.key == "up" {
                            count - 1
                        } else {
                            1
                        };
                        search.active = (active + step) % count;
                        if search.active == 0 {
                            search.scroll.set_offset(Point::default());
                        } else {
                            search.scroll.scroll_to_item(search.active + 1);
                        }
                        cx.notify();
                    }
                    _ => return,
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                input_face(input).child(
                    div()
                        .min_w_0()
                        .h_full()
                        .flex_1()
                        .child(search.input.clone()),
                ),
            )
            .children(rows);
        field.child(
            Panel::new(empty_row(panel))
                .track(&search.scroll, &search.bar, p.ink)
                .limit(px(244.))
                .exit_content(move |view| {
                    let mut input = div();
                    *input.style() = input_style.clone();
                    empty_row(exit.children(
                        view.child(
                            input_face(input).text_color(exit_ink).child(
                                div().min_w_0().flex_1().truncate().child(exit_text.clone()),
                            ),
                        ),
                    ))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn merges_markdown_tags_without_treating_markup_as_prose() {
        let text = concat!(
            "# Heading\n",
            "Review **#план**, (#Next-step) and #release_25.\n",
            "`#inline-code` [#link](https://example.test/#fragment) ",
            "![#image](image.png) <https://example.test/#autolink> ",
            "https://example.test/#bare-url https://example.test/(#anchor) mail@example.test#fragment ",
            "\\#escaped and &#35;entity.\n\n",
            "    #indented-code\n\n",
            "```text\n#fenced-code\n```\n",
            "<div data-id='#attribute'>#html</div>\n",
        );
        assert_eq!(
            task_tags("＃ПЛАН, First", text),
            ["ПЛАН", "First", "Next-step", "release_25"],
        );
    }

    #[::core::prelude::v1::test]
    fn extracted_tags_keep_their_length_for_form_validation() {
        let text = format!(
            "#{} {}",
            "я".repeat(49),
            (0..24)
                .map(|i| format!("#tag-{i}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let tags = task_tags("", &text);
        assert_eq!(tags.len(), 25);
        assert_eq!(tags[0].encode_utf16().count(), 49);
    }

    #[::core::prelude::v1::test]
    fn only_a_leading_resona_chip_can_assign_a_person() {
        let link = "[@Дана](#resona-object-dana)";
        let text = format!("{link} уточнить срок");
        assert_eq!(leading_mention(&text), Some("dana"));
        assert_eq!(leading_mention(&format!("\u{feff}{text}")), Some("dana"));
        for text in [
            "Позвонить @Дана".into(),
            format!("Уточнить у {link}"),
            format!("    {link}"),
            format!("- {link}"),
            format!("> {link}"),
            format!("`{link}`"),
            format!("!{link}"),
            "[Дана](#resona-object-dana)".into(),
            "[@Дана](#resona-entry-dana)".into(),
        ] {
            assert_eq!(leading_mention(&text), None, "{text}");
        }
    }

    #[::core::prelude::v1::test]
    fn legacy_assignee_resolves_through_related_ids_and_aliases() {
        let first = json!({"id":"first", "title":"Dana", "aliases":["Дана"]});
        let second = json!({"id":"second", "title":"Дана"});
        let people = || [&first, &second].into_iter();
        assert_eq!(
            matching_person(people(), &HashSet::from(["first"]), "дана", None).as_deref(),
            Some("first"),
        );
        let both = HashSet::from(["first", "second"]);
        assert_eq!(matching_person(people(), &both, "дана", None), None);
        assert_eq!(
            matching_person(people(), &both, "дана", Some("second")).as_deref(),
            Some("second"),
        );
        assert_eq!(
            matching_person(people(), &HashSet::new(), "дана", None),
            None
        );
    }

    #[cfg(all(
        any(windows, target_os = "macos"),
        feature = "gpu-probe",
        feature = "test-channel"
    ))]
    fn with_task_app(
        exercise: impl FnOnce(&mut Resona, &mut Window, &mut Context<Resona>) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        use crate::{Page, Phase, Profile};

        let root = tempfile::tempdir()?;
        let args = [format!("--user-data-dir={}", root.path().display())];
        let mut profile = Profile::load_with_args(args)?;
        profile.library.update_settings(json!({
            "onboarded": true, "listen": false, "showTasks": true,
            "showObjects": true, "autoSync": false
        }))?;
        let mut app_cx = TestAppContext::single();
        app_cx.update(crate::editor::init);
        let window = app_cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app.page = Page::Tasks;
            app
        });
        app_cx.update(|cx| window.update(cx, exercise))?
    }

    #[cfg(all(
        any(windows, target_os = "macos"),
        feature = "gpu-probe",
        feature = "test-channel"
    ))]
    #[::core::prelude::v1::test]
    fn new_person_is_saved_with_the_task_and_survives_clearing() -> anyhow::Result<()> {
        with_task_app(|app, win, cx| {
            let create = Choice::Create("Dana".into());
            app.open_task(None, false, win, cx);
            app.open_task_assignee(win, cx);
            app.choose_task_assignee(&create, win, cx);
            assert!(app.profile.library.entries().is_empty());
            assert!(app.close_tasks_overlay(win, cx));
            assert!(app.profile.library.entries().is_empty());

            app.open_task(None, false, win, cx);
            let form = app.tasks.editor.as_ref().unwrap();
            form.title
                .update(cx, |field, cx| field.set_value("Review".into(), cx));
            form.description
                .update(cx, |field, cx| field.set_value("Read #plan".into(), cx));
            app.open_task_assignee(win, cx);
            app.choose_task_assignee(&create, win, cx);
            app.commit_task(win, cx);
            assert!(app.tasks.editor.is_none());

            let entries = app.profile.library.entries();
            let task = entries
                .iter()
                .find(|e| e.objects[0]["type"] == "task")
                .unwrap();
            let person = entries
                .iter()
                .find(|e| e.objects[0]["type"] == "person")
                .unwrap();
            let person_entry = person.id.clone();
            assert_eq!(task.objects[0]["assignee"], "Dana");
            assert_eq!(task.objects[0]["assigneeId"], person.objects[0]["id"]);
            assert_eq!(task.objects[0]["assigneeAutoRelated"], true);
            assert_eq!(task.objects[0]["tags"], json!(["plan"]));
            assert_eq!(task.objects[0]["related"], json!([person.objects[0]["id"]]));
            let id = super::super::TaskId {
                entry: task.id.clone(),
                topic: string(&task.objects[0], "id").into(),
                revision: task.updated_at,
            };
            app.open_task(Some(&id), false, win, cx);
            app.open_task_assignee(win, cx);
            app.choose_task_assignee(&Choice::Clear, win, cx);
            app.commit_task(win, cx);

            let task = &app.profile.library.get(&id.entry).unwrap().objects[0];
            assert!(task.get("assignee").is_none());
            assert!(task.get("assigneeId").is_none());
            assert!(task.get("assigneeAutoRelated").is_none());
            assert!(task.get("related").is_none());
            assert!(app.profile.library.get(&person_entry).is_some());
            Ok(())
        })
    }

    #[cfg(all(
        any(windows, target_os = "macos"),
        feature = "gpu-probe",
        feature = "test-channel"
    ))]
    #[::core::prelude::v1::test]
    fn reassignment_preserves_manual_links_and_leading_mentions() -> anyhow::Result<()> {
        with_task_app(|app, win, cx| {
            let lib = &mut app.profile.library;
            lib.create_object(json!({"id":"first", "type":"person", "title":"Dana", "at":0}))?;
            let second_entry =
                lib.create_object(json!({"id":"second", "type":"person", "title":"Dana", "at":0}))?;
            let description = "[@Dana](#resona-object-first) review #plan";
            let task_entry = lib.create_object(json!({
                "id":"task", "type":"task", "title":"Review", "at":0,
                "description":description, "related":["first"], "assignee":"Dana",
                "assigneeId":"first", "assigneeFromMention":true
            }))?;
            let task = lib.get(&task_entry).unwrap();
            let mut id = super::super::TaskId {
                entry: task_entry,
                topic: "task".into(),
                revision: task.updated_at,
            };
            app.open_task(Some(&id), false, win, cx);
            app.open_task_assignee(win, cx);
            app.choose_task_assignee(
                &Choice::Person {
                    id: "second".into(),
                    name: "Dana".into(),
                },
                win,
                cx,
            );
            app.commit_task(win, cx);
            let task = app.profile.library.get(&id.entry).unwrap();
            id.revision = task.updated_at;
            assert_eq!(task.objects[0]["assigneeId"], "second");
            assert_eq!(task.objects[0]["related"], json!(["first", "second"]));
            assert_eq!(task.objects[0]["description"], description);

            let lib = &mut app.profile.library;
            let person = lib.get(&second_entry).unwrap();
            let revision = person.updated_at;
            let mut renamed = person.objects[0].clone();
            renamed["title"] = "Daria".into();
            lib.save_object(&second_entry, revision, renamed)?;
            app.open_task(Some(&id), false, win, cx);
            let form = app.tasks.editor.as_ref().unwrap();
            assert_eq!(form.assignee.name(&form.relations), "Daria");
            assert!(!form.assignee.dirty(&form.relations));
            app.open_task_assignee(win, cx);
            app.choose_task_assignee(&Choice::Clear, win, cx);
            app.commit_task(win, cx);
            let task = app.profile.library.get(&id.entry).unwrap();
            id.revision = task.updated_at;
            assert_eq!(task.objects[0]["related"], json!(["first"]));
            assert_eq!(task.objects[0]["description"], description);
            assert!(task.objects[0].get("assigneeId").is_none());

            app.open_task(Some(&id), false, win, cx);
            let form = app.tasks.editor.as_mut().unwrap();
            let lib = &app.profile.library;
            form.assignee.description_changed(
                &format!("{description} today"),
                lib,
                &mut form.relations,
            );
            assert_eq!(form.assignee.name(&form.relations), "");
            form.assignee
                .description_changed("Review", lib, &mut form.relations);
            form.assignee
                .description_changed(description, lib, &mut form.relations);
            assert_eq!(form.assignee.name(&form.relations), "Dana");
            assert!(!form.assignee.person.as_ref().unwrap().auto_related);

            form.relations.related.clear();
            app.task_assignee_relation_removed(&HashSet::from(["first".to_owned()]), cx);
            let form = app.tasks.editor.as_mut().unwrap();
            form.relations.related.push("first".into());
            assert_eq!(form.assignee.name(&form.relations), "");

            app.profile
                .library
                .update_settings(json!({"showObjects":false}))?;
            app.open_task_assignee(win, cx);
            let form = app.tasks.editor.as_mut().unwrap();
            assert!(form.assignee.picker.is_none());
            form.assignee
                .description_changed("Review", &app.profile.library, &mut form.relations);
            form.assignee.description_changed(
                description,
                &app.profile.library,
                &mut form.relations,
            );
            assert_eq!(form.assignee.name(&form.relations), "");
            Ok(())
        })
    }
}
