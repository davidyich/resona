use super::*;
use resona_assistant::Document;

pub(super) struct Review {
    scroll: ScrollHandle,
    turn: u64,
    name: Entity<Editor>,
    source: Document,
    error: Option<String>,
}

impl Resona {
    #[cfg(all(test, windows))]
    pub(crate) fn test_document_name(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(Dialog::Document(state)) = &self.objects.dialog else {
            panic!("missing document");
        };
        state
            .name
            .update(cx, |field, cx| field.set_value(name.into(), cx));
        cx.notify();
    }
    pub(crate) fn review_document(
        &mut self,
        turn: u64,
        source: Document,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_leave_form(cx) || !self.chat.has_document(turn) {
            return;
        }
        let label = self.lang.t("Имя файла", "Filename");
        let name =
            cx.new(|cx| Editor::new(source.name.clone(), label.into(), false, cx).label(label));
        name.focus_handle(cx).focus(win, cx);
        cx.subscribe_in(&name, win, |app, _, event, win, cx| {
            if !matches!(app.objects.dialog, Some(Dialog::Document(_))) {
                return;
            }
            match event {
                EditorEvent::Submit => app.create_document(win, cx),
                EditorEvent::Escape => {
                    app.close_objects_overlay(win, cx);
                }
                EditorEvent::Change => {
                    if let Some(Dialog::Document(review)) = &mut app.objects.dialog {
                        review.error = None;
                    }
                    cx.notify();
                }
            }
        })
        .detach();
        self.objects.dialog = Some(Dialog::Document(Review {
            scroll: ScrollHandle::new(),
            turn,
            name,
            source,
            error: None,
        }));
        cx.notify();
    }
    fn create_document(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Document(state)) = &mut self.objects.dialog else {
            return;
        };
        if !self.chat.has_document(state.turn) || !self.profile.library.is_writable() {
            state.error = Some(
                self.lang
                    .t(
                        "Проверьте документ и настройки ассистента.",
                        "Review the document and assistant settings.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let mut doc = state.source.clone();
        doc.name = state.name.read(cx).value().trim().into();
        if doc.name.is_empty() {
            return;
        }
        match resona_assistant::confirm_document(&mut self.profile.library, &doc) {
            Err(e) => state.error = Some(e.to_string()),
            Ok(entry) => {
                let Some(topic) = self
                    .profile
                    .library
                    .get(&entry)
                    .and_then(|e| e.objects.first())
                    .and_then(|o| o["id"].as_str())
                    .map(str::to_owned)
                else {
                    return;
                };
                self.chat
                    .created_document(state.turn, &entry, &topic, doc.name);
                self.objects.dismiss();
                self.visit_chat_file(&entry, &topic, win, cx);
            }
        }
        cx.notify();
    }
    pub(crate) fn visit_chat_file(
        &mut self,
        entry: &str,
        topic: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_leave_form(cx) {
            return;
        }
        if self.profile.library.get(entry).is_none_or(|e| {
            !e.objects
                .iter()
                .any(|o| o["id"] == topic && o["file"].is_object())
        }) {
            self.object_error(resona_library::Error::NotFound);
            cx.notify();
            return;
        }
        self.search_open = false;
        self.open_object(entry, topic, cx);
        self.open_material(win, cx);
    }
    pub(super) fn document_review(&self, s: &Review, cx: &Context<Self>) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let title = l.t("Создать Markdown-файл", "Create Markdown file");
        let cancel = l.t("Отмена", "Cancel");
        let create = l.t("Создать файл", "Create file");
        let enabled = !s.name.read(cx).value().trim().is_empty()
            && self.chat.has_document(s.turn)
            && self.profile.library.is_writable();
        let buttons = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.))
            .child(
                p.secondary_button("cancel-document", cancel)
                    .h(px(36.))
                    .px(px(12.))
                    .child(cancel)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_objects_overlay(win, cx);
                    })),
            )
            .child(
                p.primary(p.control("create-document", create), enabled)
                    .h(px(36.))
                    .px(px(12.))
                    .child(icon(include_bytes!("../../art/FileText.svg"), 15.))
                    .child(create)
                    .when(enabled, |el| {
                        el.on_click(cx.listener(|app, _, win, cx| app.create_document(win, cx)))
                    }),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .bg(p.panel)
                    .rounded(px(10.))
                    .p(px(12.))
                    .child(crate::markdown::view(&s.source.content, p)),
            )
            .child(
                div().text_size(px(13.)).text_color(p.muted).child(l.t(
                    "Файл появится в библиотеке. Его можно открыть, отредактировать и сохранить на устройство.",
                    "The file will appear in your library. You can open, edit and export it.",
                )),
            );
        self.object_panel(title)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(self.object_close(cx)),
            )
            .child(self.object_input(l.t("Имя файла", "Filename"), &s.name, 36.))
            .child(self.object_scroll_area("document-preview", &s.scroll, body))
            .when_some(s.error.clone(), |d, message| {
                d.child(
                    div()
                        .id("document-error")
                        .role(Role::Alert)
                        .flex_none()
                        .text_color(self.object_color("red"))
                        .child(message),
                )
            })
            .child(self.appearance.observe("document-actions", buttons))
    }
}

#[cfg(all(test, windows))]
pub(super) fn long_document_preview_scrolls(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};

    let scroll = ScrollHandle::new();
    root.update(cx, |app, cx| {
        app.objects.dialog = Some(Dialog::Document(Review {
            scroll: scroll.clone(),
            turn: 0,
            name: cx.new(|cx| Editor::new("Review.md".into(), "Filename".into(), false, cx)),
            source: Document {
                name: "Review.md".into(),
                title: "Review".into(),
                content: "One paragraph from a synthetic document.\n\n".repeat(90),
            },
            error: None,
        }));
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let create = root
        .read(cx)
        .appearance
        .observed_bounds("document-actions", 1)
        .context("missing Create file action")?;
    let preview = scroll.bounds();
    ensure!(preview.bottom() < create.top() && create.bottom() < win.viewport_size().height);
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: preview.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-10_000.))),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    ensure!(scroll.offset().y < px(-1000.) && scroll.offset().y == -scroll.max_offset().y);
    let mut expected = create;
    expected.origin += scroll.bounds().origin - preview.origin;
    ensure!(
        root.read(cx)
            .appearance
            .observed_bounds("document-actions", 1)
            == Some(expected)
    );
    root.update(cx, |app, cx| {
        app.close_objects_overlay(win, cx);
    });
    Ok(())
}
