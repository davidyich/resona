use super::*;
use std::{cell::Cell, rc::Rc};

pub(super) struct Choice {
    pub id: String,
    pub title: String,
}

struct Menu {
    field: Entity<Editor>,
    add: FocusHandle,
    index: usize,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
}

pub(super) struct Picker {
    trigger: FocusHandle,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    menu: Option<Menu>,
}

impl Picker {
    pub fn new(cx: &App) -> Self {
        Self {
            trigger: cx.focus_handle(),
            bounds: Default::default(),
            menu: None,
        }
    }

    pub fn open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn dismiss(&mut self) {
        self.menu = None;
    }

    fn close(&mut self, win: &mut Window, cx: &mut Context<Resona>) {
        self.dismiss();
        self.trigger.focus(win, cx);
        cx.notify();
    }
}

impl Resona {
    pub(super) fn recipe_choices(&self, query: &str) -> Vec<Choice> {
        let query = query.trim().to_lowercase();
        self.saved_recipes()
            .iter()
            .filter_map(|recipe| {
                let id = recipe["id"].as_str()?;
                let title = recipe["title"].as_str()?;
                title.to_lowercase().contains(&query).then(|| Choice {
                    id: id.into(),
                    title: title.into(),
                })
            })
            .collect()
    }

    fn selected_recipe(&self) -> Option<&str> {
        let id = self.chat.recipe.as_deref()?;
        self.saved_recipes()
            .iter()
            .find(|recipe| recipe["id"] == id)?["title"]
            .as_str()
    }

    pub(super) fn choose_chat_recipe(
        &mut self,
        id: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chat.busy() || self.chat.note_edit.is_some() {
            return;
        }
        self.chat.recipe = Some(id);
        self.chat.recipes.dismiss();
        self.chat.mentions.hide();
        self.chat.field.focus_handle(cx).focus(win, cx);
        cx.notify();
    }

    fn toggle_chat_recipes(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.chat.recipes.open() {
            self.chat.recipes.close(win, cx);
            return;
        }
        let title = self.lang.t("Найти рецепт", "Find a recipe");
        let field = cx.new(|cx| Editor::new(String::new(), title.into(), false, cx).label(title));
        cx.subscribe(&field, |app, _, event, cx| {
            if *event == EditorEvent::Change
                && let Some(menu) = app.chat.recipes.menu.as_mut()
            {
                menu.index = 0;
                menu.scroll.set_offset(Point::default());
                cx.notify();
            }
        })
        .detach();
        self.chat.mentions.hide();
        field.focus_handle(cx).focus(win, cx);
        self.chat.recipes.menu = Some(Menu {
            field,
            add: cx.focus_handle(),
            index: 0,
            scroll: ScrollHandle::new(),
            indicator: Default::default(),
        });
        cx.notify();
    }

    fn chat_recipe_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.chat.recipes.menu.as_ref() else {
            return;
        };
        let focused_search = menu.field.focus_handle(cx).is_focused(win);
        let key = &event.keystroke;
        if key.modifiers.alt || key.modifiers.control || key.modifiers.platform {
            return;
        }
        match key.key.as_str() {
            "escape" => self.chat.recipes.close(win, cx),
            "tab" if focused_search && !key.modifiers.shift && self.saved_recipes().len() < 50 => {
                menu.add.focus(win, cx);
            }
            "tab" if !focused_search && key.modifiers.shift => {
                menu.field.focus_handle(cx).focus(win, cx);
            }
            "tab" => {
                self.chat.recipes.close(win, cx);
                if !key.modifiers.shift {
                    self.chat.field.focus_handle(cx).focus(win, cx);
                }
            }
            "up" | "down" | "enter" | "home" | "end" if focused_search => {
                let query = menu.field.read(cx).value();
                if matches!(key.key.as_str(), "home" | "end") && !query.is_empty() {
                    return;
                }
                let matches = self.recipe_choices(query);
                if !matches.is_empty() {
                    let index = menu.index.min(matches.len() - 1);
                    if key.key == "enter" {
                        self.choose_chat_recipe(matches[index].id.clone(), win, cx);
                    } else if let Some(menu) = self.chat.recipes.menu.as_mut() {
                        menu.index = match key.key.as_str() {
                            "home" => 0,
                            "end" => matches.len() - 1,
                            "up" => index.saturating_sub(1),
                            _ => (index + 1).min(matches.len() - 1),
                        };
                        menu.scroll.scroll_to_item(menu.index);
                    }
                }
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn chat_recipe_open(&self) -> bool {
        self.chat.recipes.open()
    }

    pub(crate) fn chat_recipe_button(&self, cx: &Context<Self>) -> Option<Div> {
        if self.chat.note_edit.is_some() {
            return None;
        }
        let p = self.palette;
        let l = self.lang;
        let picker = &self.chat.recipes;
        let busy = self.chat.busy();
        let title = l.t("Рецепты ассистента", "Assistant recipes");
        let trigger = p
            .button("chat-recipes", title)
            .track_focus(&picker.trigger.clone().tab_stop(!busy))
            .aria_expanded(picker.open())
            .tooltip(crate::appearance::hint(title, p))
            .rounded_full()
            .size(px(32.))
            .child(icon(include_bytes!("../../art/BookOpen.svg"), 16.).text_color(p.muted))
            .when(!picker.open(), |b| {
                b.opacity(0.)
                    .group_hover("assistant-actions", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.))
            })
            .when(picker.open(), |b| b.bg(p.active))
            .when(busy, |b| b.cursor_default())
            .when(!busy, |b| {
                b.on_click(cx.listener(|app, _, win, cx| app.toggle_chat_recipes(win, cx)))
            });
        let anchor = picker.bounds.clone();
        #[cfg(test)]
        let record_trigger = self.appearance.bounds_recorder("chat-recipe-trigger");
        let wrapper = div()
            .relative()
            .flex_none()
            .size(px(32.))
            .on_children_prepainted(move |children, _, _| {
                #[cfg(test)]
                record_trigger(&children);
                if let Some(bounds) = children.first() {
                    anchor.set(*bounds);
                }
            })
            .child(trigger);
        let Some(menu) = picker.menu.as_ref() else {
            return Some(wrapper);
        };
        let query = menu.field.read(cx).value();
        let choices = self.recipe_choices(query);
        let anchor = picker.bounds.clone();
        let label = l.t("Новый рецепт", "New recipe");
        let empty = choices.is_empty().then(|| {
            if self.saved_recipes().is_empty() {
                l.t("Рецептов пока нет", "No recipes yet")
            } else {
                l.t("Совпадений нет", "No matches")
            }
        });
        let empty_row = move |text| div().px(px(8.)).py(px(6.)).text_color(p.muted).child(text);
        let mut rows = crate::picker::ExitRows::default();
        let mut options = div()
            .id("chat-recipe-options")
            .role(Role::ListBox)
            .aria_label(title)
            .max_h(px(144.))
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .when_some(empty, |d, text| d.child(empty_row(text)))
            .children(choices.into_iter().enumerate().map(|(index, choice)| {
                let id = choice.id;
                let name = choice.title;
                let active = index == menu.index;
                let selected = self.chat.recipe.as_deref() == Some(id.as_str());
                p.button(("chat-recipe-option", index), name.clone())
                    .role(Role::ListBoxOption)
                    .aria_selected(selected)
                    .tab_stop(false)
                    .h(px(32.))
                    .flex_none()
                    .px(px(8.))
                    .justify_start()
                    .when(active, |b| b.bg(p.active).aria_active_descendant())
                    .map(|option| {
                        rows.row(option, move |option| {
                            option
                                .child(
                                    icon(include_bytes!("../../art/BookOpen.svg"), 15.)
                                        .text_color(p.muted),
                                )
                                .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                                .when(selected, |d| {
                                    d.child(
                                        icon(include_bytes!("../../art/Check.svg"), 14.)
                                            .text_color(p.ink),
                                    )
                                })
                        })
                    })
                    .on_mouse_move(cx.listener(move |app, _, _, cx| {
                        if let Some(menu) = app.chat.recipes.menu.as_mut()
                            && menu.index != index
                        {
                            menu.index = index;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, win, _| win.prevent_default())
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.choose_chat_recipe(id.clone(), win, cx)
                    }))
            }));
        let options_style = options.style().clone();
        let search = move |field: AnyElement| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .px(px(8.))
                .bg(p.secondary)
                .rounded(px(9.))
                .child(icon(include_bytes!("../../art/Search.svg"), 15.).text_color(p.muted))
                .child(div().flex_1().min_w_0().h_full().child(field))
        };
        let mut footer = crate::picker::ExitRows::default();
        let popover = div()
            .id("chat-recipes-popover")
            .role(Role::Dialog)
            .aria_label(title)
            .occlude()
            .bg(p.card)
            .w(px(272.))
            .rounded(px(13.))
            .p(px(4.))
            .shadow(p.floating_shadow())
            .flex()
            .flex_col()
            .gap(px(4.))
            .capture_key_down(cx.listener(Self::chat_recipe_key))
            .on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, win, cx| {
                if event.button == MouseButton::Left && !anchor.get().contains(&event.position) {
                    app.chat.recipes.close(win, cx);
                }
            }))
            .child(search(menu.field.clone().into_any_element()))
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .child(options)
                    .child(menu.indicator.for_content(&menu.scroll, p.ink)),
            )
            .when(self.saved_recipes().len() < 50, |el| {
                el.child(
                    self.appearance.observe(
                        "chat-recipe-add",
                        div().child(
                            p.button("chat-recipe-add", label)
                                .track_focus(&menu.add)
                                .h(px(32.))
                                .flex_none()
                                .px(px(8.))
                                .w_full()
                                .justify_start()
                                .map(|option| {
                                    footer.row(option, move |option| {
                                        option
                                            .child(
                                                icon(include_bytes!("../../art/Plus.svg"), 15.)
                                                    .text_color(p.muted),
                                            )
                                            .child(label)
                                    })
                                })
                                .on_click(cx.listener(|app, _, win, cx| {
                                    app.chat.recipes.close(win, cx);
                                    app.edit_recipe(None, win, cx);
                                })),
                        ),
                    ),
                )
            });
        let empty_query = query.is_empty();
        let search_text: SharedString = if empty_query {
            title.into()
        } else {
            query.to_owned().into()
        };
        let scroll = menu.scroll.clone();
        Some(
            wrapper.child(
                crate::picker::Panel::new(popover)
                    .exit_content(move |view| {
                        let mut options = div().id("chat-recipe-exit-options");
                        *options.style() = options_style.clone();
                        let offset = ScrollHandle::new();
                        offset.set_offset(scroll.offset());
                        let options = options
                            .overflow_hidden()
                            .track_scroll(&offset)
                            .when_some(empty, |d, text| d.child(empty_row(text)));
                        let query = div()
                            .flex()
                            .items_center()
                            .h_full()
                            .truncate()
                            .text_color(if empty_query { p.muted } else { p.ink })
                            .child(search_text.clone());
                        footer.children(
                            view.child(search(query.into_any_element()))
                                .child(div().min_h_0().child(rows.children(options))),
                        )
                    })
                    .frame(self.appearance.observe("chat-recipes-popover", div()))
                    .align_right(),
            ),
        )
    }

    pub(super) fn chat_recipe_token(&self, cx: &Context<Self>) -> Option<Div> {
        let title = self.selected_recipe()?.to_owned();
        if self.chat.note_edit.is_some() {
            return None;
        }
        let p = self.palette;
        let l = self.lang;
        let remove = format!("{} {title}", l.t("Убрать рецепт", "Remove recipe"));
        let run = format!("{} {title}", l.t("Запустить рецепт", "Run recipe"));
        let can_run = !self.chat.busy() && !self.schedule.busy() && !self.calendar.summary_busy();
        Some(
            self.appearance.observe(
                "chat-recipe-token",
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(28.))
                    .gap(px(4.))
                    .pl(px(8.))
                    .pr(px(2.))
                    .rounded(px(10.))
                    .bg(p.secondary)
                    .text_size(px(12.))
                    .child(icon(include_bytes!("../../art/BookOpen.svg"), 13.).text_color(p.muted))
                    .child(div().max_w(px(128.)).truncate().child(title))
                    .child(
                        p.button("run-chat-recipe", run.clone())
                            .size(px(24.))
                            .rounded(px(8.))
                            .tooltip(crate::appearance::hint(run, p))
                            .child(
                                icon(include_bytes!("../../art/PlayOutline.svg"), 13.)
                                    .text_color(p.ink),
                            )
                            .when(!can_run, |d| {
                                d.opacity(0.5).tab_stop(false).cursor_default()
                            })
                            .when(can_run, |d| {
                                d.on_click(cx.listener(|app, _, win, cx| {
                                    if let Some(id) = app.chat.recipe.clone()
                                        && app.run_recipe(&id, cx)
                                    {
                                        app.chat.recipe = None;
                                        app.chat.field.focus_handle(cx).focus(win, cx);
                                        cx.notify();
                                    }
                                }))
                            }),
                    )
                    .child(
                        p.button("remove-chat-recipe", remove.clone())
                            .size(px(24.))
                            .rounded(px(8.))
                            .tooltip(crate::appearance::hint(remove, p))
                            .child(icon(include_bytes!("../../art/X.svg"), 13.).text_color(p.muted))
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.chat.recipe = None;
                                app.chat.field.focus_handle(cx).focus(win, cx);
                                cx.notify();
                            })),
                    ),
            ),
        )
    }
}

#[cfg(all(test, windows))]
pub(super) fn verify_picker(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};

    let press = |key, win: &mut Window, cx: &mut App| -> anyhow::Result<()> {
        let keystroke = Keystroke::parse(key)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };
    let english = "c125694c-664f-4f4e-8559-303d62048741";
    let russian = "c125694c-664f-4f4e-8559-303d62048742";
    root.update(cx, |app, cx| -> anyhow::Result<()> {
        let recipe = |id, title| json!({"id":id,"title":title,"prompt":"Make a note","types":["meeting"],"days":7,
            "range":"relative","from":"","to":"","repeat":"manual","time":"18:00","weekday":1,"since":0});
        app.profile.library.update_settings(json!({
            "recipes":[recipe(english, "Weekly review"), recipe(russian, "Неделя проекта")]
        }))?;
        app.chat.clear(cx);
        app.chat.active = true;
        app.chat.hint_hidden = true;
        app.search_open = true;
        app.chat.field.update(cx, |field, cx| {
            field.set_value("Question draft".into(), cx);
            field.focus_handle(cx).focus(win, cx);
        });
        cx.notify();
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    press("tab", win, cx)?;
    ensure!(root.read(cx).chat.recipes.trigger.is_focused(win));
    press("enter", win, cx)?;
    let app = root.read(cx);
    let menu = app
        .chat
        .recipes
        .menu
        .as_ref()
        .context("missing recipe picker")?;
    ensure!(menu.field.focus_handle(cx).is_focused(win));
    let bounds = |id, cx: &App| root.read(cx).appearance.observed_bounds(id, 0).context(id);
    let trigger = bounds("chat-recipe-trigger", cx)?;
    let panel = bounds("chat-recipes-popover", cx)?;
    ensure!((trigger.top() - panel.bottom() - px(5.)).abs() <= px(1.));
    ensure!(panel.top() >= px(12.) && panel.right() <= win.viewport_size().width - px(12.));
    press("escape", win, cx)?;
    ensure!(
        !root.read(cx).chat_recipe_open() && root.read(cx).chat.recipes.trigger.is_focused(win)
    );

    crate::objects::test_click(root, "chat-recipe-trigger", 0, win, cx)?;
    let field = root
        .read(cx)
        .chat
        .recipes
        .menu
        .as_ref()
        .context("pointer did not open recipes")?
        .field
        .clone();
    field.update(cx, |field, cx| field.set_value("НЕД".into(), cx));
    win.refresh();
    win.draw(cx).clear(cx);
    let menu = root
        .read(cx)
        .chat
        .recipes
        .menu
        .as_ref()
        .context("recipe picker closed while filtering")?;
    let (text, _, _) = field
        .read(cx)
        .dimensions()
        .context("missing recipe query layout")?;
    ensure!(
        text.size.width > px(100.) && text.size.height >= px(20.),
        "invisible recipe query: {text:?}"
    );
    let row = menu
        .scroll
        .bounds_for_item(0)
        .context("missing filtered recipe")?;
    ensure!(row.size.height == px(32.) && menu.scroll.bounds_for_item(1).is_none());
    press("enter", win, cx)?;
    let app = root.read(cx);
    ensure!(app.chat.recipe.as_deref() == Some(russian));
    ensure!(!app.schedule.busy() && !app.chat.busy() && !app.chat_recipe_open());
    ensure!(app.chat.field.read(cx).value() == "Question draft" && app.chat.hint_hidden);

    crate::objects::test_click(root, "chat-recipe-trigger", 0, win, cx)?;
    press("tab", win, cx)?;
    ensure!(
        root.read(cx)
            .chat
            .recipes
            .menu
            .as_ref()
            .is_some_and(|menu| menu.add.is_focused(win))
    );
    press("enter", win, cx)?;
    ensure!(root.read(cx).schedule.open() && !root.read(cx).chat_recipe_open());
    press("escape", win, cx)?;
    let app = root.read(cx);
    ensure!(!app.schedule.open() && app.chat.recipes.trigger.is_focused(win));
    ensure!(app.search_open && app.chat.field.read(cx).value() == "Question draft");

    root.update(cx, |app, cx| {
        app.chat.mentions.changed();
        app.chat.field.update(cx, |field, cx| {
            field.set_value("Draft @weekly / keep this".into(), cx);
            field.place_caret("Draft @weekly".len(), win, cx);
            field.focus_handle(cx).focus(win, cx);
        });
        cx.notify();
    });
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).chat.mentions.open());
    press("enter", win, cx)?;
    let app = root.read(cx);
    ensure!(app.chat.recipe.as_deref() == Some(english) && !app.chat.mentions.open());
    ensure!(app.chat.field.read(cx).value() == "Draft  / keep this");
    ensure!(!app.schedule.busy() && !app.chat.busy() && app.chat.hint_hidden);
    Ok(())
}
