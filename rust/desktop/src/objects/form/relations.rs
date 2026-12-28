use super::*;
use resona_library::{
    normalize_topic_text as normalize,
    objects::{CatalogType, Group, UnlinkRelation, object_mention_ids, unlink_object_mentions},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelationHost {
    Object,
    Task,
}

impl RelationHost {
    fn state(self, app: &mut Resona) -> Option<&mut Relations> {
        match self {
            Self::Object => {
                if let Some(Dialog::Editor(edit)) = &mut app.objects.dialog {
                    Some(&mut edit.relations)
                } else {
                    None
                }
            }
            Self::Task => app.task_relations_mut(),
        }
    }
}

pub(crate) struct Relations {
    pub(crate) created: Vec<Value>,
    pub(crate) related: Vec<String>,
    pub(crate) unlinked: Vec<UnlinkRelation>,
    pub(super) query: Entity<Editor>,
    description: Entity<Editor>,
    mentions: RefCell<(String, Vec<String>)>,
    draft_index: cache::Draft,
    original: Option<(String, Value)>,
    host: RelationHost,
    active: usize,
    open: bool,
    kind: String,
    pub(crate) kind_picker: Picker,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
}

#[derive(Clone)]
enum Choice {
    Existing {
        id: String,
        kind: String,
        title: String,
        aliases: String,
    },
    New {
        kind: String,
        title: String,
        label: String,
    },
}
impl Choice {
    fn title(&self) -> &str {
        match self {
            Self::Existing { title, .. } | Self::New { title, .. } => title,
        }
    }
    fn kind(&self) -> &str {
        match self {
            Self::Existing { kind, .. } | Self::New { kind, .. } => kind,
        }
    }
}

impl Relations {
    pub(crate) fn hide_choices(&mut self) {
        self.reset(false);
    }

    fn filter(&self, kind: &str) -> bool {
        self.kind.is_empty() || self.kind == kind
    }
    fn reset(&mut self, open: bool) {
        self.active = 0;
        self.open = open;
        self.kind_picker.dismiss();
        self.scroll.set_offset(Point::default());
    }

    pub(crate) fn new(
        host: RelationHost,
        entry: Option<&str>,
        topic: &Value,
        description: &Entity<Editor>,
        l: Language,
        cx: &mut Context<Resona>,
    ) -> Self {
        let field = cx.new(|cx| {
            Editor::new(
                String::new(),
                if host == RelationHost::Task {
                    l.t(
                        "Связать с проектом или объектом…",
                        "Link a project or object…",
                    )
                } else {
                    l.t("Найти или создать…", "Find or create…")
                }
                .into(),
                false,
                cx,
            )
            .label(l.t(
                "Найти или создать связанный объект",
                "Find or create a related object",
            ))
        });
        cx.subscribe(&field, move |app, editor, event, cx| {
            if let Some(state) = host.state(app)
                && state.query == editor
            {
                match event {
                    EditorEvent::Change => state.reset(true),
                    EditorEvent::Escape if state.open => state.reset(false),
                    EditorEvent::Escape if host == RelationHost::Object => {
                        app.objects.close_dialog()
                    }
                    _ => {}
                }
                cx.notify()
            }
        })
        .detach();
        cx.subscribe(description, move |app, editor, event, cx| {
            if !matches!(event, EditorEvent::Change) {
                return;
            }
            let Some(state) = host
                .state(app)
                .filter(|s| s.description == editor && !s.unlinked.is_empty())
            else {
                return;
            };
            let mentions = state.mentions(cx).to_vec();
            if mentions.is_empty() {
                return;
            }
            let pending = state.unlinked.clone();
            let kept: Vec<_> = {
                let index = app.objects.cache.index(&app.profile.library);
                let mentioned: HashSet<_> =
                    mentions.iter().filter_map(|id| index.key(id)).collect();
                pending
                    .into_iter()
                    .filter(|pair| {
                        !index
                            .key(&pair.target_id)
                            .is_some_and(|key| mentioned.contains(key))
                    })
                    .collect()
            };
            if let Some(state) = host.state(app)
                && kept.len() != state.unlinked.len()
            {
                state.unlinked = kept;
                cx.notify();
            }
        })
        .detach();
        Self {
            host,
            query: field,
            description: description.clone(),
            mentions: RefCell::default(),
            draft_index: cache::Draft::default(),
            original: entry.map(|e| (e.to_owned(), topic.clone())),
            related: list(&topic["related"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            created: Vec::new(),
            unlinked: Vec::new(),
            active: 0,
            open: false,
            kind: String::new(),
            kind_picker: Picker::new(cx),
            scroll: ScrollHandle::new(),
            indicator: Default::default(),
        }
    }

    pub(super) fn draft_topic(&self, topic: &Value, cx: &App) -> Value {
        let mut next = topic.clone();
        next["description"] = self.description.read(cx).value().into();
        next["related"] = json!(self.related);
        next
    }

    pub(super) fn mentions(&self, cx: &App) -> Ref<'_, [String]> {
        let text = self.description.read(cx).value();
        if self.mentions.borrow().0 != text {
            self.mentions
                .replace((text.to_owned(), object_mention_ids(text)));
        }
        Ref::map(self.mentions.borrow(), |(_, ids)| ids.as_slice())
    }

    fn unlink(
        &mut self,
        id: &str,
        ids: &HashSet<String>,
        persisted: bool,
        cx: &mut Context<Resona>,
    ) {
        self.related.retain(|other| !ids.contains(other));
        self.description.update(cx, |field, cx| {
            let text = unlink_object_mentions(field.value(), ids);
            field.set_value(text, cx);
        });
        if persisted
            && let Some((_, topic)) = &self.original
            && !self.unlinked.iter().any(|pair| pair.target_id == id)
        {
            self.unlinked.push(UnlinkRelation {
                source_id: string(&topic["id"]).to_owned(),
                target_id: id.into(),
            });
        }
        cx.notify();
    }
    fn choose_relation(&mut self, choice: &Choice, win: &mut Window, cx: &mut Context<Resona>) {
        if self.related.len() >= 64 {
            return;
        }
        let id = match choice {
            Choice::Existing { id, .. } => id.clone(),
            Choice::New { kind, title, label } => {
                let id = Uuid::new_v4().to_string();
                let mut topic = json!({"id":id,"type":kind,"at":0,"origin":"manual","title":title});
                if kind.starts_with("custom:") {
                    topic["type"] = "custom".into();
                    topic["customType"] = label.as_str().into();
                }
                self.created.push(topic);
                id
            }
        };
        self.unlinked.retain(|pair| pair.target_id != id);
        if !self.related.contains(&id) {
            self.related.push(id);
        }
        self.reset(false);
        self.query
            .update(cx, |field, cx| field.set_value(String::new(), cx));
        self.query.focus_handle(cx).focus(win, cx);
        cx.notify();
    }
}

fn label(t: &CatalogType, l: Language) -> String {
    if t.key.starts_with("custom:") {
        t.label.clone()
    } else {
        type_label(&t.key, l == Language::Ru, false).to_owned()
    }
}

impl Resona {
    // Match the object editor's revision cache. Expanding details or typing
    // plain text must not rebuild the entire library graph on every frame.
    pub(crate) fn task_relations(&self, state: &Relations, cx: &Context<Self>) -> Stateful<Div> {
        let lib = &self.profile.library;
        let mentions = state.mentions(cx);
        let index = if let Some((entry, topic)) = state.original.as_ref() {
            state.draft_index.index(lib, &mentions, &state.related, || {
                (entry.as_str(), state.draft_topic(topic, cx))
            })
        } else {
            self.objects.cache.index(lib)
        };
        let current = state
            .original
            .as_ref()
            .and_then(|(_, topic)| index.group(lib, &topic_key(topic)));
        self.cached_object_relations(
            state,
            &index,
            current.as_ref(),
            &mentions,
            &self.objects.cache.catalog(lib),
            cx,
        )
    }

    pub(super) fn cached_object_relations(
        &self,
        state: &Relations,
        index: &cache::Index,
        current: Option<&Group<'_>>,
        mentions: &[String],
        catalog: &[CatalogType],
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let lib = &self.profile.library;
        let (p, l) = (self.palette, self.lang);
        let host = state.host;
        let object_form = host == RelationHost::Object;
        let inset = 2.;
        let badge_size = 24.;
        let badge_inset = (FIELD_HEIGHT - badge_size) * 0.5;
        let radius = if object_form { badge_inset + 6. } else { 10. };
        let item_height = px(if object_form {
            FIELD_HEIGHT - 2. * inset
        } else {
            30.
        });
        let mut chips = div()
            .flex()
            .flex_wrap()
            .gap(px(if object_form { 8. } else { 6. }));
        let own = current
            .map(|g| g.key.clone())
            .or_else(|| state.original.as_ref().map(|(_, topic)| topic_key(topic)));
        let group_for = |id: &str| index.key(id).and_then(|key| index.group(lib, key));
        let mut selected = Vec::new();
        let mut included = HashSet::new();
        for id in &state.related {
            let canonical = index
                .key(id)
                .and_then(|key| index.primary(lib, key))
                .map(|item| item.id())
                .unwrap_or(id);
            if included.insert(canonical.to_owned()) {
                selected.push((canonical.to_owned(), false));
            }
        }
        let valid = selected.len() < 64;
        let incoming = current
            .into_iter()
            .flat_map(|group| group.links.iter().map(String::as_str))
            .chain(mentions.iter().filter_map(|id| index.key(id)));
        let removed: HashSet<_> = state
            .unlinked
            .iter()
            .filter_map(|pair| index.key(&pair.target_id))
            .collect();
        for key in incoming {
            if Some(key) == own.as_deref() || removed.contains(key) {
                continue;
            }
            let Some(primary) = index.primary(lib, key) else {
                continue;
            };
            let id = primary.id();
            if included.insert(id.to_owned()) {
                selected.push((id.to_owned(), true));
            }
        }
        let mut skip = HashSet::new();
        let has_chips = !selected.is_empty();
        for (i, (id, incoming)) in selected.into_iter().enumerate() {
            let group = group_for(&id).filter(|g| Some(&g.key) != own.as_ref());
            let topic = group
                .as_ref()
                .map(|g| g.primary.topic)
                .or_else(|| state.created.iter().find(|c| c["id"] == id));
            if let Some(topic) = topic {
                skip.insert(topic_key(topic));
            }
            let ids = group
                .as_ref()
                .map(|g| {
                    g.occurrences
                        .iter()
                        .map(|o| o.id().to_owned())
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_else(|| HashSet::from([id.clone()]));
            let persisted = group.is_some();
            let title = topic
                .map(|item| string(&item["title"]))
                .unwrap_or_else(|| l.t("Недоступный объект", "Unavailable object"))
                .to_owned();
            let unlink = format!("{}{title}", l.t("Убрать связь с ", "Unlink "));
            let icon_size = if object_form { 16. } else { 14. };
            let colors = self.object_card_colors(topic);
            let glyph = topic
                .map(|t| self.object_symbol(t, icon_size))
                .unwrap_or_else(|| icon(symbol("Link2"), icon_size))
                .text_color(colors.glyph);
            let glyph = div()
                .size(px(badge_size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(colors.badge)
                .child(glyph);
            let mut chip = div()
                .id(("relation-chip", i))
                .group("relation-chip")
                .map(crate::style::animate_control)
                .bg(colors.fill)
                .hover(move |style| style.bg(colors.hover))
                .flex()
                .rounded(px(radius))
                .p(px(inset))
                .min_w_0()
                .max_w_full()
                .when(object_form, |d| {
                    d.h(px(FIELD_HEIGHT))
                        .pl(px(badge_inset))
                        .min_w(px(144.))
                        .gap(px(inset))
                        .text_color(p.ink)
                })
                .items_center();
            let text = div().min_w_0().truncate().child(title.clone());
            if let Some(group) = group
                && object_form
            {
                let key = group.key.clone();
                let hint = if incoming {
                    l.t("Входящая связь", "Incoming link").to_owned()
                } else {
                    self.object_label(group.primary.topic)
                };
                chip = chip.child(
                    p.control(
                        ("relation", i),
                        format!("{}{title}", l.t("Открыть ", "Open ")),
                    )
                    .h(item_height)
                    .flex_grow(1.)
                    .justify_start()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(14.))
                    .rounded(px(radius - inset))
                    .map(|button| ObjectCardColors::focus(p, button))
                    .min_w_0()
                    .gap(px(6.))
                    .tooltip(crate::appearance::hint(hint, p))
                    .child(glyph)
                    .child(text)
                    .on_click(cx.listener(move |app, _, win, cx| {
                        let previous = app.objects.cursor;
                        app.inspect_primary(&key, cx);
                        if app.objects.cursor != previous
                            && let Some(Dialog::Editor(edit)) = &app.objects.dialog
                        {
                            edit.title.focus_handle(cx).focus(win, cx);
                        }
                    })),
                );
            } else {
                chip = chip.child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .h(item_height)
                        .gap(px(6.))
                        .when(!object_form, |d| d.px(px(8.)))
                        .when(object_form, |d| d.flex_grow(1.).text_size(px(14.)))
                        .child(glyph)
                        .child(text),
                );
            }
            chip = chip.child(
                p.control(("remove-relation", i), unlink.clone())
                    .map(|button| ObjectCardColors::focus(p, button))
                    .map(|button| ObjectCardColors::reveal(button, "relation-chip"))
                    .w(px(if object_form { 32. } else { 27. }))
                    .h(item_height)
                    .rounded(px(radius - inset))
                    .flex_none()
                    .tooltip(crate::appearance::hint(unlink, p))
                    .child(icon(include_bytes!("../../../art/X.svg"), 13.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(state) = host.state(app) {
                            state.unlink(&id, &ids, persisted, cx);
                            if object_form {
                                state.query.focus_handle(cx).focus(win, cx);
                            }
                            if host == RelationHost::Task {
                                app.task_assignee_relation_removed(&ids, cx);
                            }
                        }
                    })),
            );
            chips = chips.child(chip);
        }
        let chips = self.appearance.observe("related-objects", chips);
        let all_types = l.t("Все типы", "All types");
        let mut types = vec![(String::new(), all_types.to_owned())];
        for key in ["project", "person", "term", "fact", "task"] {
            if key != "task" || self.profile.library.settings()["showTasks"] != false {
                types.push((
                    key.into(),
                    type_label(key, l == Language::Ru, false).to_owned(),
                ));
            }
        }
        types.extend(
            catalog
                .iter()
                .filter(|t| t.key.starts_with("custom:"))
                .map(|t| (t.key.clone(), label(t, l))),
        );
        let needle = state.query.read(cx).value().trim();
        let query = normalize(needle);
        let mut choices = vec![];
        if valid && (state.open || !query.is_empty()) {
            let mut used = HashSet::new();
            for topic in index.candidates(lib).chain(state.created.iter()) {
                let key = topic_key(topic);
                if Some(&key) == own.as_ref() {
                    continue;
                }
                let kind = topic_type_key(topic);
                if !state.filter(&kind) {
                    continue;
                }
                let title = string(&topic["title"]);
                let aliases = list(&topic["aliases"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>();
                if std::iter::once(title)
                    .chain(aliases.iter().copied())
                    .any(|s| normalize(s) == query)
                {
                    used.insert(kind.clone());
                }
                if skip.contains(&key) {
                    continue;
                }
                let aliases = aliases
                    .into_iter()
                    .map(str::to_owned)
                    .chain(std::iter::once(self.object_label(topic)))
                    .collect::<Vec<_>>()
                    .join(" · ");
                if query.is_empty() || normalize(&format!("{title} {aliases}")).contains(&query) {
                    choices.push(Choice::Existing {
                        id: string(&topic["id"]).to_owned(),
                        kind,
                        title: title.to_owned(),
                        aliases,
                    });
                }
            }
            choices.sort_by_cached_key(|c| normalize(c.title()));
            choices.truncate(60);
            if !query.is_empty() && needle.encode_utf16().count() <= 240 {
                for (kind, label) in types
                    .iter()
                    .skip(1)
                    .filter(|(k, _)| state.filter(k) && !used.contains(k))
                {
                    choices.push(Choice::New {
                        kind: kind.clone(),
                        title: needle.to_owned(),
                        label: label.clone(),
                    });
                }
            }
        }
        let choices = std::rc::Rc::new(choices);
        let active = state.active.min(choices.len().saturating_sub(1));
        let options = choices.clone();
        let filter = types
            .iter()
            .find(|(k, _)| k == &state.kind)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| all_types.to_owned());
        let heading = l.t("Проекты и связи", "Projects and relations");
        let panel = div()
            .id("object-relations")
            .role(Role::Group)
            .aria_label(l.t("Связи", "Relations"))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(if object_form { 6. } else { 8. }))
            .when(host != RelationHost::Task, |panel| {
                panel.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(icon(symbol("Link2"), 14.).text_color(p.muted))
                        .child(heading),
                )
            });
        let height = px(if object_form {
            FIELD_HEIGHT
        } else {
            crate::settings::ACTION_HEIGHT
        });
        let field_fill = if p.glass {
            p.secondary
        } else if object_form {
            p.active
        } else {
            p.panel
        };
        let mut row = div()
            .id("object-relation-row")
            .relative()
            .flex()
            .gap(px(8.))
            .items_center()
            .h(height)
            .flex_none()
            .child(
                div()
                    .id("object-relation-search")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .rounded(px(9.))
                    .px(px(10.))
                    .bg(field_fill)
                    .when(valid, |d| {
                        d.flex()
                            .items_center()
                            .gap(px(7.))
                            .child(
                                icon(include_bytes!("../../../art/Search.svg"), 15.)
                                    .text_color(p.muted),
                            )
                            .child(div().min_w_0().h_full().flex_1().child(state.query.clone()))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                if let Some(state) = host.state(app) {
                                    state.reset(true);
                                    state.query.focus_handle(cx).focus(win, cx);
                                    cx.notify();
                                }
                            }))
                    })
                    .when(!valid, |d| {
                        d.flex()
                            .items_center()
                            .text_color(p.muted)
                            .child(l.t("До 64 связей", "Up to 64 relations"))
                    })
                    .capture_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                        let Some(state) = host.state(app) else {
                            return;
                        };

                        let n = options.len().max(1);
                        match ev.keystroke.key.as_str() {
                            "escape" if state.open => state.reset(false),
                            "up" | "down" => {
                                state.open = true;
                                state.active =
                                    (active + if ev.keystroke.key == "up" { n - 1 } else { 1 }) % n;
                                state.scroll.scroll_to_item(state.active);
                            }
                            "enter" if state.open => {
                                if let Some(option) = options.get(active) {
                                    state.choose_relation(option, win, cx)
                                }
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
        let filter_label = l.t("Тип связанного объекта", "Related object type");
        let trigger = p
            .control("object-relation-filter", filter_label)
            .aria_value(filter.clone())
            .h(height)
            .w_full()
            .px(px(10.))
            .bg(field_fill)
            .child(div().min_w_0().truncate().child(filter))
            .child(
                icon(include_bytes!("../../../art/ChevronDown.svg"), 14.)
                    .flex_none()
                    .text_color(p.muted),
            );
        row = row.child(
            if valid {
                state.kind_picker.render(
                    trigger
                        .role(Role::ComboBox)
                        .when(state.kind_picker.is_open(), |d| d.bg(p.secondary_hover()))
                        .hover(|style| style.bg(p.secondary_hover())),
                    Menu {
                        id: "object-relation-kind-options",
                        label: filter_label,
                        height,
                        multiple: false,
                        rows: types
                            .into_iter()
                            .map(|(key, label)| OptionRow {
                                selected: key == state.kind,
                                glyph: (!key.is_empty())
                                    .then(|| OptionIcon::new(self.type_glyph(&key), 15.)),
                                key,
                                label,
                            })
                            .collect(),
                    },
                    self,
                    cx,
                    move |app| host.state(app).map(|state| &mut state.kind_picker),
                    move |app, key, win, cx| {
                        if let Some(state) = host.state(app) {
                            state.kind = key.into();
                            state.reset(true);
                            state.query.focus_handle(cx).focus(win, cx);
                        }
                    },
                )
            } else {
                div().child(trigger.role(Role::Label).cursor_default().tab_stop(false))
            }
            .flex_none()
            .w(px(if state.kind.is_empty() { 110. } else { 142. }))
            .max_w(relative(0.38)),
        );
        if !state.kind_picker.is_open() && state.open && valid {
            let mut rows = crate::picker::ExitRows::default();
            let mut results = div()
                .id("object-relation-results")
                .role(Role::ListBox)
                .aria_label(l.t("Объекты", "Objects"))
                .flex()
                .flex_col()
                .flex_none()
                .w(px(380.))
                .bg(p.popup_surface(28.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(move |app, _, _, cx| {
                    if let Some(state) = host.state(app) {
                        state.open = false;
                        cx.notify();
                    }
                }))
                .shadow(p.floating_shadow())
                .rounded(px(12.))
                .gap(px(2.))
                .p(px(5.));
            for (i, option) in choices.iter().enumerate() {
                let caption = match option {
                    Choice::Existing { aliases, .. } => aliases.clone(),
                    Choice::New { label, .. } => format!("{} · {label}", l.t("Создать", "Create")),
                };
                let title = option.title().to_owned();
                let (glyph, color) = if matches!(option, Choice::New { .. }) {
                    (include_bytes!("../../../art/Plus.svg").as_slice(), p.muted)
                } else {
                    self.type_glyph(option.kind())
                };
                let option = option.clone();
                results = results.child(
                    p.menu_item(
                        ("object-relation-choice", i),
                        format!("{title} · {caption}"),
                    )
                    .role(Role::ListBoxOption)
                    .aria_selected(i == active)
                    .h(px(44.))
                    .px(px(10.))
                    .justify_start()
                    .flex_none()
                    .tab_stop(false)
                    .when(i == active, |d| d.bg(p.menu_hover()))
                    .map(|option| {
                        rows.row(option, move |option| {
                            option.child(icon(glyph, 15.).text_color(color)).child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(div().truncate().child(title.clone()))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(p.muted)
                                            .child(caption.clone()),
                                    ),
                            )
                        })
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(state) = host.state(app) {
                            state.choose_relation(&option, win, cx)
                        }
                    })),
                );
            }
            let empty = choices.is_empty();
            let empty_row = move |list: Stateful<Div>| {
                list.when(empty, |d| {
                    d.child(
                        div()
                            .p(px(10.))
                            .text_color(p.muted)
                            .child(l.t("Нет доступных объектов", "No available objects")),
                    )
                })
            };
            row = row.child(
                crate::picker::Panel::new(empty_row(results))
                    .exit_content(move |list| empty_row(rows.children(list)))
                    .track(&state.scroll, &state.indicator, p.ink)
                    .limit(px(260.)),
            );
        }
        panel.child(row).when(has_chips, |d| d.child(chips))
    }
}
