use super::*;

pub(super) struct Menu {
    turn: u64,
    panel: FocusHandle,
    rows: Vec<FocusHandle>,
    pub(super) scroll: ScrollHandle,
    scrollbar: crate::scrollbar::Scrollbar,
}

impl Resona {
    pub(crate) fn chat_sources_open(&self) -> bool {
        self.chat.active && self.search_open && self.chat.sources.is_some()
    }

    pub(super) fn refresh_chat_sources(&mut self) {
        if let Some(menu) = &self.chat.sources
            && !self.chat_turn_current(menu.turn)
        {
            self.chat.sources = None;
        }
    }

    pub(super) fn chat_turn_current(&self, id: u64) -> bool {
        self.chat
            .turns
            .iter()
            .any(|turn| turn.id == id && turn.library == ChatLibrary::current(self))
    }

    fn toggle_chat_sources(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        if self
            .chat
            .sources
            .as_ref()
            .is_some_and(|menu| menu.turn == id)
        {
            self.close_chat_sources(win, cx);
            return;
        }
        if !self.chat.active || !self.search_open || !self.chat_turn_current(id) {
            return;
        }
        let Some(reply) = self
            .chat
            .turns
            .iter()
            .find(|t| t.id == id)
            .and_then(Turn::answer)
        else {
            return;
        };
        let menu = Menu {
            turn: id,
            panel: cx.focus_handle(),
            rows: reply.sources.iter().map(|_| cx.focus_handle()).collect(),
            scroll: ScrollHandle::new(),
            scrollbar: Default::default(),
        };
        self.chat.mentions.hide();
        self.chat.recipes.dismiss();
        menu.rows.first().unwrap_or(&menu.panel).focus(win, cx);
        self.chat.sources = Some(menu);
        cx.notify();
    }

    pub(crate) fn close_chat_sources(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.chat.sources.take() else {
            return;
        };
        if self.chat_turn_current(menu.turn)
            && let Some(turn) = self.chat.turns.iter().find(|t| t.id == menu.turn)
        {
            // GPUI can scroll a focused control into view on keyboard input.
            let offset = self.chat.log.offset();
            turn.sources_trigger.focus(win, cx);
            self.chat.log.set_offset(offset);
        }
        cx.notify();
    }

    fn chat_sources_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.chat.sources else {
            return;
        };
        let key = &event.keystroke;
        if key.modifiers.alt || key.modifiers.control || key.modifiers.platform {
            return;
        }
        match key.key.as_str() {
            "escape" => self.close_chat_sources(win, cx),
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "tab" => {
                if let Some(last) = menu.rows.len().checked_sub(1) {
                    let current = menu
                        .rows
                        .iter()
                        .position(|row| row.is_focused(win))
                        .unwrap_or(0);
                    let page = ((menu.scroll.bounds().size.height / px(34.)) as usize).max(1);
                    let index = match key.key.as_str() {
                        "home" => 0,
                        "end" => last,
                        "up" => current.saturating_sub(1),
                        "down" => (current + 1).min(last),
                        "pageup" => current.saturating_sub(page),
                        "pagedown" => (current + page).min(last),
                        _ if key.modifiers.shift => current.checked_sub(1).unwrap_or(last),
                        _ if current == last => 0,
                        _ => current + 1,
                    };
                    menu.rows[index].focus(win, cx);
                    menu.scroll.scroll_to_item(index);
                }
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn open_chat_source(
        &mut self,
        id: u64,
        index: usize,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.chat_sources_open()
            || self
                .chat
                .sources
                .as_ref()
                .is_none_or(|menu| menu.turn != id)
            || !self.chat_turn_current(id)
        {
            return;
        }
        let Some(source) = self
            .chat
            .turns
            .iter()
            .find(|t| t.id == id)
            .and_then(Turn::answer)
            .and_then(|reply| reply.sources.get(index))
        else {
            return;
        };
        let (entry, object) = (source.id.clone(), source.object_id.clone());
        self.visit_chat_source(&entry, object.as_deref(), win, cx);
    }

    pub(super) fn chat_sources_button(
        &self,
        turn: &Turn,
        reply: &Reply,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let p = self.palette;
        let l = self.lang;
        let coverage = context_notice(&reply.coverage, l);
        if reply.sources.is_empty() && coverage.is_none() {
            return None;
        }
        let title = l.t("Источники", "Sources");
        let count = reply.sources.len();
        let id = turn.id;
        let menu = self.chat.sources.as_ref().filter(|menu| menu.turn == id);
        let trigger = p
            .button(("chat-sources", id), format!("{title} · {count}"))
            .track_focus(&turn.sources_trigger)
            .aria_expanded(menu.is_some())
            .h(px(24.))
            .px(px(6.))
            .gap(px(4.))
            .rounded(px(7.))
            .text_size(px(12.))
            .text_color(p.muted)
            .when(menu.is_some(), |b| b.bg(p.active).text_color(p.ink))
            .child(title)
            .child(count.to_string())
            .child(icon(include_bytes!("../../art/ChevronDown.svg"), 12.))
            .capture_key_down(|event, win, cx| {
                if event.is_held && event.keystroke.key == "escape" {
                    win.prevent_default();
                    cx.stop_propagation();
                }
            })
            .on_click(cx.listener(move |app, _, win, cx| app.toggle_chat_sources(id, win, cx)));
        let wrapper = div().relative().self_start().child(trigger);
        let Some(menu) = menu else {
            return Some(wrapper);
        };
        let anchor = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let bounds = anchor.clone();
        let wrapper = wrapper.on_children_prepainted(move |children, _, _| {
            if let Some(bounds_of_trigger) = children.first() {
                bounds.set(*bounds_of_trigger);
            }
        });
        let trigger_bounds = anchor.clone();
        let mut rows = crate::picker::ExitRows::default();
        let list = div()
            .id("chat-source-rows")
            .occlude()
            .rounded(px(13.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .role(Role::Dialog)
            .aria_label(title)
            .track_focus(&menu.panel)
            .tab_stop(false)
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(288.))
            .p(px(4.))
            .overflow_hidden()
            .capture_key_down(cx.listener(Self::chat_sources_key))
            .on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, win, cx| {
                if event.button == MouseButton::Left
                    && !trigger_bounds.get().contains(&event.position)
                {
                    app.close_chat_sources(win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .children(reply.sources.iter().zip(&menu.rows).enumerate().map(
                |(index, (source, focus))| {
                    // Citations refer to positions in the full context sent to the model.
                    let position = format!("[{}]", index + 1);
                    let label = source.label().to_owned();
                    let title = format!("{position} {label}");
                    p.button(("chat-source", index), title.clone())
                        .track_focus(focus)
                        .tab_stop(false)
                        .tooltip(crate::appearance::hint(title, p))
                        .flex_none()
                        .h(px(32.))
                        .pl(px(6.))
                        .pr(crate::scrollbar::GUTTER)
                        .justify_start()
                        .map(|option| {
                            rows.row(option, move |row| {
                                row.child(
                                    div()
                                        .w(px(26.))
                                        .flex_none()
                                        .text_color(p.muted)
                                        .child(position.clone()),
                                )
                                .child(div().min_w_0().flex_1().truncate().child(label.clone()))
                            })
                        })
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.open_chat_source(id, index, win, cx)
                        }))
                },
            ))
            .when_some(coverage, |list, coverage| {
                let note = div()
                    .id("coverage")
                    .flex_none()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(p.muted);
                list.child(rows.row(note, move |note| note.child(coverage.clone())))
            });
        Some(
            wrapper.child(
                crate::picker::Panel::new(list)
                    .key(("chat-source-popup", id))
                    .at(anchor)
                    .exit_rows(rows)
                    .limit(px(244.))
                    .track(&menu.scroll, &menu.scrollbar, p.ink),
            ),
        )
    }
}

fn context_notice(coverage: &assistant::Coverage, l: Language) -> Option<String> {
    let mut details = Vec::new();
    if coverage.truncated {
        details.push(
            l.t(
                "Использованы фрагменты источников.",
                "Source excerpts were used.",
            )
            .to_owned(),
        );
    }
    for (label, count) in [
        (
            l.t("Не вошло источников", "Sources outside the limit"),
            coverage.omitted_sources,
        ),
        (
            l.t(
                "Недоступно или без читаемого текста",
                "Unavailable or without readable text",
            ),
            coverage.unreadable_sources,
        ),
    ] {
        if count > 0 {
            details.push(match l {
                Language::Zh => format!("{label}：{count}。"),
                _ => format!("{label}: {count}."),
            });
        }
    }
    (!details.is_empty()).then(|| details.join(" "))
}

#[cfg(all(test, windows))]
pub(super) fn verify_popup(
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
    root.update(cx, |app, cx| -> anyhow::Result<()> {
        let entry = app
            .profile
            .library
            .entries()
            .into_iter()
            .find(|entry| entry.objects.iter().any(|object| object["id"] == "primary"))
            .context("missing synthetic project")?;
        let id = app.chat.generation.wrapping_add(1);
        let sources = (1..=47)
            .map(|i| assistant::Source {
                id: entry.id.clone(),
                kind: entry.kind.clone(),
                title: entry.title.clone(),
                snippet: format!("Synthetic excerpt {i}"),
                object_id: (i == 47).then(|| "primary".into()),
                object_title: Some(format!("Synthetic source {i}")),
                object_type: Some("project".into()),
            })
            .collect();
        let library = ChatLibrary::current(app);
        app.chat.clear(cx);
        app.chat.active = true;
        app.search_open = true;
        app.chat.turns.push(Turn {
            id,
            task_space: Vec::new(),
            request: Question {
                question: "Summarize the synthetic excerpts".into(),
                history: Vec::new(),
                references: Vec::new(),
                note_edit: None,
            },
            library,
            status: TurnStatus::Waiting,
            reply: None,
            created: Vec::new(),
            applied: false,
            file: None,
            sources_trigger: cx.focus_handle().tab_stop(true),
        });
        app.finish_chat(
            0,
            Ok(Reply {
                answer: "Beginning of the reply [47].\n\n".to_owned()
                    + &"A paragraph of the long synthetic reply.\n\n".repeat(32),
                sources,
                coverage: assistant::Coverage {
                    truncated: true,
                    ..Default::default()
                },
                proposal: None,
                creation: None,
                document: None,
            }),
            false,
            cx,
        );
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    let log = root.read(cx).chat.log.clone();
    let start = log
        .bounds_for_item(reply_row(0))
        .context("missing reply layout")?
        .top();
    ensure!((start + log.offset().y - log.bounds().top()).abs() < px(1.));
    ensure!(
        log.offset().y > -log.max_offset().y,
        "long reply opened at its end"
    );
    log.scroll_to_bottom();
    win.refresh();
    win.draw(cx).clear(cx);
    let trigger = root.read(cx).chat.turns[0].sources_trigger.clone();
    trigger.focus(win, cx);
    win.draw(cx).clear(cx);
    let offset = log.offset();
    press("enter", win, cx)?;
    let menu = root
        .read(cx)
        .chat
        .sources
        .as_ref()
        .context("missing sources popup")?;
    ensure!(menu.rows[0].is_focused(win) && menu.rows.len() == 47);
    ensure!(menu.scroll.bounds_for_item(46).is_some() && menu.scroll.max_offset().y > px(0.));
    press("end", win, cx)?;
    let menu = root
        .read(cx)
        .chat
        .sources
        .as_ref()
        .context("sources popup closed on End")?;
    ensure!(menu.rows[46].is_focused(win) && menu.scroll.offset().y < px(0.));
    press("tab", win, cx)?;
    ensure!(
        root.read(cx)
            .chat
            .sources
            .as_ref()
            .is_some_and(|m| m.rows[0].is_focused(win))
    );
    press("escape", win, cx)?;
    ensure!(root.read(cx).search_open && root.read(cx).chat.sources.is_none());
    ensure!(trigger.is_focused(win) && log.offset() == offset);
    press("enter", win, cx)?;
    let position = point(px(10.), win.viewport_size().height / 2.);
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).search_open && root.read(cx).chat.sources.is_none());
    ensure!(trigger.is_focused(win) && log.offset() == offset);
    press("enter", win, cx)?;
    press("end", win, cx)?;
    press("enter", win, cx)?;
    let app = root.read(cx);
    ensure!(app.objects.has_editor() && !app.search_open && app.chat.sources.is_none());
    Ok(())
}
