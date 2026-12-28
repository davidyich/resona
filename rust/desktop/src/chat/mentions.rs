use super::*;
use assistant::{Mention, MentionKind, match_mentions, mention_options};
use serde_json::json;
use std::ops::Range;
#[cfg(all(test, windows))]
mod render_test;

#[derive(Default)]
pub(super) struct Mentions {
    revision: Option<(u64, Language)>,
    building: Option<Task<()>>,
    catalog: Vec<Mention>,
    rows: Vec<usize>,
    recipes: Vec<recipes::Choice>,
    active: usize,
    span: Option<Range<usize>>,
    query: String,
    hidden: bool,
    scroll: ScrollHandle,
    scrollbar: crate::scrollbar::Scrollbar,
    caret: Option<usize>,
}

fn trigger(text: &str, caret: Option<usize>) -> Option<Range<usize>> {
    let end = caret?;
    let before = text.get(..end)?;
    let start = before.rfind('@')?;
    if before[..start]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace())
        || before[start..].contains('\n')
    {
        return None;
    }
    Some(start..end)
}

impl Mentions {
    pub(super) fn changed(&mut self) {
        self.hidden = false;
        self.span = None;
        self.active = 0;
    }
    pub(super) fn hide(&mut self) {
        self.hidden = true;
        self.span = None;
        self.rows.clear();
        self.recipes.clear();
        self.active = 0;
    }
    pub(super) fn open(&self) -> bool {
        self.span.is_some()
    }
    fn len(&self) -> usize {
        self.rows.len() + self.recipes.len()
    }

    fn source(&self, index: usize) -> Option<&Mention> {
        index
            .checked_sub(self.recipes.len())
            .and_then(|i| self.rows.get(i))
            .and_then(|i| self.catalog.get(*i))
    }
    pub(super) fn observe(&mut self, field: &Editor) -> bool {
        let caret = field.mention_caret();
        let changed = caret != self.caret;
        self.caret = caret;
        changed
    }
    fn select(&mut self, index: usize) {
        self.active = index;
        if index == 0 {
            self.scroll.set_offset(Point::default());
        } else {
            self.scroll.scroll_to_item(index);
        }
    }
}

impl Resona {
    #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
    pub(crate) fn mention_fixture_status(&self, cx: &App, win: &Window) -> String {
        let m = &self.chat.mentions;
        let field = self.chat.field.read(cx);
        format!(
            "active={} field={} focused={} caret={:?} hidden={} open={} loading={} hits={}/{} selected={} refs={} revision={:?}/{}",
            self.chat.active,
            field.value().len(),
            field.focus_handle(cx).is_focused(win),
            field.mention_caret(),
            m.hidden,
            m.open(),
            m.building.is_some(),
            m.rows.len(),
            m.catalog.len(),
            m.active,
            self.chat.references.len(),
            m.revision.map(|r| r.0),
            self.profile.library.revision()
        )
    }

    #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
    pub(crate) fn mention_fixture_ready(&self, id: &str, chosen: bool) -> bool {
        let m = &self.chat.mentions;
        if chosen {
            return !m.open() && self.chat.references == [Reference::entry(id)];
        }
        m.open()
            && m.building.is_none()
            && m.source(m.active)
                .is_some_and(|row| row.reference == Reference::entry(id))
    }

    pub fn refresh_chat(&mut self, cx: &mut Context<Self>) {
        self.refresh_note_draft();
        self.refresh_chat_preferences(cx);
        if !self.chat.active || !self.search_open || !self.chat_available() {
            self.chat.mentions.span = None;
            self.chat.recipes.dismiss();
            self.chat.sources = None;
            return;
        }
        self.refresh_chat_sources();
        if self.chat.note_edit.is_some() || self.chat.busy() {
            self.chat.recipes.dismiss();
        }
        let lib = &self.profile.library;
        let prefs = lib.settings();
        let field = self.chat.field.read(cx);
        let busy = self.chat.busy();
        let sources_available = self.chat.references.len() < assistant::MAX_REFERENCES;
        let recipes_available = self.chat.note_edit.is_none() && !self.saved_recipes().is_empty();
        let span =
            if busy || self.chat.mentions.hidden || (!sources_available && !recipes_available) {
                None
            } else {
                trigger(field.value(), field.mention_caret())
            };
        let revision = (lib.revision(), self.lang);
        let recipes = span.as_ref().and_then(|span| {
            let m = &self.chat.mentions;
            let query = &field.value()[span.start + 1..span.end];
            (m.revision != Some(revision) || m.span.as_ref() != Some(span) || m.query != query)
                .then(|| {
                    if recipes_available {
                        self.recipe_choices(query)
                    } else {
                        Vec::new()
                    }
                })
        });
        let m = &mut self.chat.mentions;
        if m.revision.is_some_and(|r| r != revision) {
            *m = Mentions {
                hidden: m.hidden,
                ..Default::default()
            };
        }
        let Some(span) = span else {
            m.span = None;
            return;
        };
        if m.revision.is_none() {
            let mut entries = lib.shared_entries();
            let options = json!({"uiLanguage":self.lang.code(),"showObjects":prefs["showObjects"],"showTasks":prefs["showTasks"]});
            m.revision = Some(revision);
            m.building = Some(cx.spawn(async move |this, cx| {
                let rows = cx
                    .background_executor()
                    .spawn(async move {
                        entries.sort_by_key(|e| std::cmp::Reverse(e.created_at));
                        mention_options(
                            &entries.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
                            &options,
                        )
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let m = &mut app.chat.mentions;
                    if m.revision == Some(revision) {
                        m.catalog = rows;
                        m.building = None;
                        m.span = None;
                        cx.notify();
                    }
                });
            }));
        }
        let query = &field.value()[span.start + 1..span.end];
        if m.span.as_ref() != Some(&span) || m.query != query {
            m.rows = if sources_available {
                match_mentions(&m.catalog, &self.chat.references, query)
            } else {
                Vec::new()
            };
            if let Some(recipes) = recipes {
                m.recipes = recipes;
            }
            m.query = query.to_owned();
            m.span = Some(span);
            m.select(0);
        }
    }

    fn remove_mention(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.chat.busy() || index >= self.chat.references.len() {
            return;
        }
        if index == 0 && self.chat.note_edit.is_some() {
            self.chat.reset_composer(cx);
        } else {
            self.chat.references.remove(index);
            self.chat.mentions.span = None;
        }
        self.chat.field.focus_handle(cx).focus(win, cx);
        cx.notify();
    }

    fn choose_mention(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.chat.busy() {
            return;
        }
        let m = &mut self.chat.mentions;
        let Some(span) = m.span.clone() else { return };
        let field = self.chat.field.read(cx);
        if m.revision != Some((self.profile.library.revision(), self.lang))
            || trigger(field.value(), field.mention_caret()) != Some(span.clone())
        {
            return;
        }
        let recipe = m.recipes.get(index).map(|row| row.id.clone());
        if recipe.is_none() {
            let Some(row) = m.source(index) else { return };
            if self.chat.references.len() >= assistant::MAX_REFERENCES
                || self.chat.references.contains(&row.reference)
            {
                return;
            }
            self.chat.references.push(row.reference.clone());
        }
        let mut text = field.value().to_owned();
        text.replace_range(span.clone(), "");
        m.hide();
        self.chat.field.update(cx, |field, cx| {
            field.set_value(text, cx);
            field.place_caret(span.start, win, cx);
            field.focus_handle(cx).focus(win, cx);
        });
        if let Some(id) = recipe {
            self.choose_chat_recipe(id, win, cx);
        }
        cx.notify();
    }

    pub fn mention_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let field = self.chat.field.read(cx);
        if !field.focus_handle(cx).is_focused(win)
            || field.mention_caret().is_none()
            || self.chat.busy()
        {
            return;
        }
        let m = &mut self.chat.mentions;
        if key == "backspace"
            && field.value().is_empty()
            && self.chat.recipe.is_some()
            && self.chat.note_edit.is_none()
        {
            self.chat.recipe = None;
        } else if key == "backspace" && field.value().is_empty() && !self.chat.references.is_empty()
        {
            self.remove_mention(self.chat.references.len() - 1, win, cx);
        } else if m.open() && !event.keystroke.modifiers.shift {
            let n = m.len();
            match key {
                "escape" => m.hide(),
                "enter" if n == 0 => (),
                "up" | "down" if n > 0 => {
                    m.select((m.active + if key == "up" { n - 1 } else { 1 }) % n)
                }
                "enter" | "tab" if n > 0 => {
                    let i = m.active;
                    self.choose_mention(i, win, cx);
                }
                _ => return,
            }
        } else {
            return;
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn mention_tokens(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let refs = &self.chat.references;
        let recipe = self.chat_recipe_token(cx);
        if refs.is_empty() && recipe.is_none() {
            return None;
        }
        let (p, l) = (self.palette, self.lang);
        let busy = self.chat.busy();
        Some(
            div()
                .id("chat-tokens")
                .role(Role::Group)
                .aria_label(if recipe.is_some() {
                    l.t("Источники и рецепт", "Sources and recipe")
                } else {
                    l.t("Источники", "Sources")
                })
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .pt(px(10.))
                .overflow_x_scroll()
                .children(refs.iter().enumerate().filter_map(|(i, r)| {
                    let title = r.title(&self.profile.library)?;
                    let label = format!("{} {title}", l.t("Убрать источник", "Remove source"));
                    Some(
                        p.control(("remove-source", i), label)
                            .tooltip(crate::appearance::hint(title.to_owned(), p))
                            .h(px(28.))
                            .flex_none()
                            .max_w(px(172.))
                            .gap(px(6.))
                            .pl(px(10.))
                            .pr(px(8.))
                            .rounded(px(10.))
                            .bg(p.accent.opacity(0.12))
                            .text_color(p.accent)
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(div().min_w_0().truncate().child(format!("@{title}")))
                            .child(
                                icon(include_bytes!("../../art/X.svg"), 13.)
                                    .text_color(p.accent)
                                    .flex_none(),
                            )
                            .when(busy, |b| b.cursor_default().tab_stop(false))
                            .when(!busy, |b| {
                                b.hover(|d| d.bg(p.accent.opacity(0.20)))
                                    .on_mouse_down(MouseButton::Left, |_, win, _| {
                                        win.prevent_default()
                                    })
                                    .on_click(cx.listener(move |app, _, win, cx| {
                                        app.remove_mention(i, win, cx)
                                    }))
                            }),
                    )
                }))
                .children(recipe),
        )
    }

    pub(super) fn mention_menu(&self, height: Pixels, cx: &Context<Self>) -> Div {
        let m = &self.chat.mentions;
        let (p, l) = (self.palette, self.lang);
        let height = px(310.).min(height) - px(20.);
        let day_breaks = m
            .rows
            .windows(2)
            .filter(|pair| m.catalog[pair[0]].day_key != m.catalog[pair[1]].day_key)
            .count();
        let header_height = if m.rows.is_empty() {
            0
        } else {
            24 + day_breaks * 30
        };
        let content_height = (m.rows.len() * 54 + m.recipes.len() * 36 + header_height) as f32
            + m.len().saturating_sub(1) as f32 * crate::picker::OPTION_GAP;
        let has_scroll = px(content_height) > height;
        let body = div().relative().py(px(10.)).px(px(6.));
        let mut menu = crate::picker::option_list()
            .id("chat-mentions")
            .role(Role::ListBox)
            .aria_label(if m.recipes.is_empty() {
                l.t("Источники", "Sources")
            } else {
                l.t("Источники и рецепты", "Sources and recipes")
            })
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&m.scroll)
            .when(has_scroll, |el| el.pr(px(10.)));
        if m.len() == 0 {
            let status = if m.building.is_some() {
                l.t("Ищем…", "Searching…")
            } else {
                l.t("Совпадений нет", "No matches")
            };
            return body.child(menu.child(div().px(px(10.)).text_color(p.muted).child(status)));
        }
        menu = menu.children(m.recipes.iter().enumerate().map(|(index, recipe)| {
            let current = index == m.active;
            let label = format!("{} · {}", recipe.title, l.t("Рецепт", "Recipe"));
            p.menu_item(("mention-recipe", index), label)
                .role(Role::ListBoxOption)
                .flex_none()
                .aria_selected(current)
                .tab_stop(false)
                .gap(px(8.))
                .h(px(36.))
                .px(px(10.))
                .w_full()
                .justify_start()
                .when(current, |el| el.bg(p.menu_hover()))
                .child(icon(include_bytes!("../../art/BookOpen.svg"), 16.).text_color(p.muted))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .child(recipe.title.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(l.t("Рецепт", "Recipe")),
                )
                .on_mouse_move(cx.listener(move |app, _, _, cx| {
                    if app.chat.mentions.active != index {
                        app.chat.mentions.active = index;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                .on_click(cx.listener(move |app, _, win, cx| app.choose_mention(index, win, cx)))
        }));
        for (i, &item) in m.rows.iter().enumerate() {
            let row = &m.catalog[item];
            let glyph: &'static [u8] = match row.kind {
                MentionKind::Meeting => include_bytes!("../../art/Video.svg"),
                MentionKind::Note | MentionKind::File => include_bytes!("../../art/FileText.svg"),
                MentionKind::Summary => include_bytes!("../../art/ClipboardList.svg"),
                MentionKind::Object => include_bytes!("../../art/Shapes.svg"),
            };
            let index = i + m.recipes.len();
            let current = index == m.active;
            let date = i == 0 || m.catalog[m.rows[i - 1]].day_key != row.day_key;
            let label = format!("{} · {} · {}", row.title, row.detail, row.date);
            let option = p
                .menu_item(("chat-mention", i), label)
                .role(Role::ListBoxOption)
                .aria_selected(current)
                .tab_stop(false)
                .gap(px(10.))
                .h(px(54.))
                .rounded(px(12.))
                .px(px(10.))
                .w_full()
                .justify_start()
                .tooltip(crate::appearance::hint(row.title.clone(), p))
                .when(current, |el| el.bg(p.menu_hover()))
                .child(
                    icon(glyph, 17.)
                        .text_color(if current { p.ink } else { p.muted })
                        .flex_none(),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .flex_col()
                        .line_height(px(18.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(row.detail.clone()),
                        ),
                )
                .on_mouse_move(cx.listener(move |app, _, _, cx| {
                    if app.chat.mentions.active != index {
                        app.chat.mentions.active = index;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                .on_click(cx.listener(move |app, _, win, cx| app.choose_mention(index, win, cx)));
            menu = menu.child(
                div()
                    .flex_none()
                    .when(date, |d| {
                        d.child(
                            div()
                                .px(px(10.))
                                .pt(px(if i == 0 { 2. } else { 8. }))
                                .pb(px(4.))
                                .line_height(px(18.))
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(row.date.clone()),
                        )
                    })
                    .child(option),
            );
        }
        body.child(menu)
            .child(m.scrollbar.for_content(&m.scroll, p.ink))
    }
}
