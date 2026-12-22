use super::*;
use crate::editor::{EditorLink, Navigate, References};
use resona_library::{AttachmentSource, Error, MarkdownAttachment};
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct Material {
    pub(super) scroll: ScrollHandle,
    token: Arc<()>,
    entry: String,
    source: AttachmentSource,
    pub(super) content: Option<MarkdownAttachment>,
    pub(super) editor: Entity<Editor>,
    pub(super) preview: bool,
    pub(super) saving: bool,
    pub(super) error: Option<&'static str>,
}

impl Material {
    fn dirty(&self, cx: &App) -> bool {
        self.content
            .as_ref()
            .is_some_and(|c| c.editable && self.editor.read(cx).value() != c.text)
    }

    fn failure(&mut self, e: Error, l: Language) {
        self.error = Some(match e {
            Error::NotFound => l.t(
                "Оригинал файла хранится на устройстве записи.",
                "The original is stored on the device that recorded it.",
            ),
            Error::Changed => l.t(
                "Запись изменилась. Откройте её ещё раз.",
                "Recording changed. Reopen it and try again.",
            ),
            _ if self.saving => l.t("Не удалось сохранить файл.", "Could not save this file."),
            _ => l.t("Не удалось открыть файл.", "Could not open this file."),
        });
        self.saving = false;
    }
}

pub(in crate::objects) fn thumbnail(source: AttachmentSource) -> Option<Arc<RenderImage>> {
    let bytes = source.read(true).ok()??;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let mut pixels = if image.width().max(image.height()) > 128 {
        image.thumbnail(128, 128).into_rgba8()
    } else {
        image.into_rgba8()
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

impl Form {
    pub(super) fn load_thumbnail(&self, lib: &resona_library::Library, cx: &mut Context<Resona>) {
        let Some(t) = &self.original else { return };
        let file = &t.topic["file"];
        if !string(&file["mime"]).starts_with("image/") {
            return;
        }
        let Ok(source) = lib.attachment_source(&t.entry, string(&file["id"])) else {
            return;
        };
        let form_id = self.title.entity_id();
        cx.spawn(async move |this, cx| {
            if let Some(image) = cx.background_spawn(async move { thumbnail(source) }).await {
                this.update(cx, |app, cx| {
                    if let Some(Dialog::Editor(edit)) = &mut app.objects.dialog
                        && edit.title.entity_id() == form_id
                    {
                        edit.thumbnail = Some(image);
                        cx.notify();
                    }
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }
}

impl Resona {
    pub(in crate::objects) fn open_material(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return;
        };
        if edit.material.is_some() {
            return;
        }
        let Some(original) = &edit.original else {
            return;
        };
        let name = string(&original.topic["file"]["id"]);
        let source = match self
            .profile
            .library
            .attachment_source(&original.entry, name)
        {
            Ok(source) => source,
            Err(e) => {
                self.object_error(e);
                cx.notify();
                return;
            }
        };
        let lang = self.lang;
        let label = lang.t("Текст Markdown-файла", "Markdown file text");
        let refs = References::new(&self.profile.library, lang, Some(&original.entry), None)
            .with_palette(self.palette);
        let scroll = ScrollHandle::new();
        let editor = cx.new(|cx| {
            Editor::new(String::new(), String::new(), true, cx)
                .markdown(lang)
                .references(refs)
                .label(label)
                .document_flow(panel_editor_scroll(&scroll))
        });
        let token = Arc::new(());
        let target = token.clone();
        cx.subscribe(&editor, move |app, _, event, cx| {
            if app.material_active(&target) {
                if matches!(event, EditorEvent::Escape) {
                    app.close_material(false, cx);
                }
                cx.notify()
            }
        })
        .detach();
        edit.material = Some(Material {
            scroll,
            token: token.clone(),
            entry: original.entry.clone(),
            source: source.clone(),
            content: None,
            editor,
            preview: false,
            saving: false,
            error: None,
        });
        self.focus.focus(win, cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.read_markdown() })
                .await;
            this.update(cx, |app, cx| {
                if !app.material_active(&token) {
                    return;
                }
                let Some(Dialog::Editor(edit)) = &mut app.objects.dialog else {
                    return;
                };
                let Some(state) = &mut edit.material else {
                    return;
                };
                match result {
                    Ok(mut doc)
                        if edit
                            .original
                            .as_ref()
                            .is_some_and(|t| t.revision == doc.revision) =>
                    {
                        doc.text = doc
                            .text
                            .strip_prefix('\u{feff}')
                            .unwrap_or(&doc.text)
                            .replace("\r\n", "\n");
                        state
                            .editor
                            .update(cx, |field, cx| field.set_value(doc.text.clone(), cx));
                        state.content = Some(doc);
                    }
                    Ok(_) => state.failure(Error::Changed, app.lang),
                    Err(e) => state.failure(e, app.lang),
                }
                cx.notify()
            })?;
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    fn material_active(&self, token: &Arc<()>) -> bool {
        matches!(&self.objects.dialog,Some(Dialog::Editor(edit)) if edit.material.as_ref().is_some_and(|m|Arc::ptr_eq(&m.token,token)))
    }

    pub(in crate::objects) fn close_material(
        &mut self,
        discard: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return false;
        };
        let Some(state) = &edit.material else {
            return false;
        };
        if !state.saving && (discard || !state.dirty(cx)) {
            edit.material = None;
            cx.notify();
        }
        true
    }

    pub(super) fn save_material(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Editor(edit)) = &mut self.objects.dialog else {
            return;
        };
        let Some(state) = &mut edit.material else {
            return;
        };
        let Some(doc) = &state.content else { return };
        if state.saving || !state.dirty(cx) {
            return;
        }
        let revision = doc.revision;
        let source = state.source.clone();
        let token = state.token.clone();
        let text = state.editor.read(cx).value().to_owned();
        state.error = None;
        state.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let pending = cx
                .background_spawn(async move { source.stage_markdown(revision, &text) })
                .await;
            this.update(cx, |app, cx| {
                if !app.material_active(&token) {
                    return;
                }
                let Some(Dialog::Editor(edit)) = &mut app.objects.dialog else {
                    return;
                };
                let Some(old) = &edit.original else { return };
                let lib = &mut app.profile.library;
                let result = pending
                    .and_then(|pending| lib.commit_markdown(pending))
                    .and_then(|_| {
                        let entry = lib.get(&old.entry).ok_or(Error::NotFound)?;
                        let topic = entry
                            .objects
                            .iter()
                            .find(|o| o["id"] == old.id())
                            .ok_or(Error::NotFound)?;
                        Ok(Target::new(entry, topic))
                    });
                match result {
                    Ok(target) => {
                        for item in &mut app.objects.history {
                            if item.entry == target.entry && item.id() == target.id() {
                                *item = target.clone();
                            }
                        }
                        edit.original = Some(target);
                        edit.material = None;
                    }
                    Err(e) => {
                        if let Some(state) = &mut edit.material {
                            state.failure(e, app.lang)
                        }
                    }
                }
                cx.notify();
            })?;
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub(super) fn material_action(&self, edit: &Form, target: &Target, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .flex_wrap()
            .text_size(px(14.));
        let button = |id, label: &'static str, pic| {
            p.secondary_button(id, label)
                .flex_none()
                .h(px(36.))
                .px(px(10.))
                .child(icon(pic, 15.).text_color(p.muted))
                .child(label)
        };
        let file = &target.topic["file"];
        if file["id"].is_string() {
            let size = file["size"].as_u64().unwrap_or_default();
            let amount = if size < 1048576 {
                format!("{}{}", size.div_ceil(1024), l.t(" КБ", " KB"))
            } else {
                format!("{:.1}{}", size as f64 / 1048576., l.t(" МБ", " MB"))
            };
            let name = string(&file["name"]);
            let thumb = div()
                .size(px(64.))
                .flex_none()
                .bg(p.active)
                .rounded(px(10.))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center();
            let thumb = if let Some(image) = &edit.thumbnail {
                thumb.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
            } else {
                thumb.child(
                    icon(include_bytes!("../../../art/FileText.svg"), 18.).text_color(p.muted),
                )
            };
            row = row.child(thumb).child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().truncate().child(name.to_owned()))
                    .child(div().text_size(px(12.)).text_color(p.muted).child(amount)),
            );
            let extension = name.rsplit_once('.').map(|(_, ext)| ext);
            if extension.is_some_and(|ext| {
                ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
            }) {
                row = row.child(
                    button(
                        "material-open",
                        l.t("Открыть", "Open"),
                        include_bytes!("../../../art/Pencil.svg").as_slice(),
                    )
                    .on_click(cx.listener(|app, _, win, cx| app.open_material(win, cx))),
                );
            }
            row.child(
                button(
                    "material-export",
                    l.t("Сохранить как…", "Save as…"),
                    include_bytes!("../../../art/Download.svg").as_slice(),
                )
                .when(matches!(edit.export, export::Export::Pending), |button| {
                    button.opacity(0.5).tab_stop(false).cursor_default()
                })
                .when(!matches!(edit.export, export::Export::Pending), |button| {
                    button.on_click(cx.listener(|app, _, _, cx| app.export_attachment(cx)))
                }),
            )
        } else {
            let url = string(&target.topic["url"]).to_owned();
            row.child(div().flex_1().min_w_0().truncate().child(url.clone()))
                .child(
                    button("material-url", l.t("Открыть", "Open"), icons::OPEN).on_click(
                        cx.listener(move |app, _, _, cx| app.open_attachment_link(&url, cx)),
                    ),
                )
        }
    }

    pub(super) fn render_material(&self, state: &Material, cx: &Context<Self>) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let name = state.source.name();
        let mut panel = self.object_panel(name).w(px(720.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_none()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_owned()),
                )
                .child(self.object_close(cx)),
        );
        let dirty = state.dirty(cx);
        let editable = state.content.as_ref().is_some_and(|c| c.editable);
        if state.content.is_some() {
            let content = div().min_h(px(140.)).rounded(px(12.)).bg(p.panel);
            let body = if !editable || state.preview || state.saving {
                let text = state.editor.read(cx).value();
                let preview = if text.contains("#resona-") {
                    // A dirty preview still shows the current names and icons. Only a
                    // clean document can hand navigation back to the object editor.
                    let open = (!dirty && !state.saving).then(|| {
                        let token = state.token.clone();
                        Rc::new(cx.listener(move |app, link: &EditorLink, win, cx| {
                            if !app.material_active(&token) {
                                return;
                            }
                            app.close_material(false, cx);
                            if !app.material_active(&token) {
                                app.follow_reference(link, win, cx);
                            }
                        })) as Navigate
                    });
                    crate::markdown::linked_preview(
                        text,
                        p,
                        &self.note_references(&state.entry),
                        open,
                    )
                } else {
                    crate::markdown::view(text, p)
                };
                content.child(preview)
            } else {
                content.p(px(13.)).child(state.editor.clone())
            };
            panel = panel.child(self.object_scroll_area("material-content", &state.scroll, body));
        } else if state.error.is_none() {
            panel = panel.child(
                div()
                    .id("open-file")
                    .role(Role::Status)
                    .text_color(p.muted)
                    .child(l.t("Открываем файл…", "Opening file…")),
            );
        }
        if let Some(e) = state.error {
            panel = panel.child(
                div()
                    .id("material-error")
                    .role(Role::Alert)
                    .text_color(self.object_color("red"))
                    .child(e),
            );
        }
        let mut actions = div()
            .flex()
            .gap(px(8.))
            .flex_wrap()
            .flex_none()
            .justify_end();
        let enabled = !state.saving;
        let secondary = |id, label: &'static str| {
            p.secondary_action(p.control(id, label), enabled)
                .h(px(36.))
                .px(px(12.))
                .child(label)
        };
        if editable {
            let label = if state.preview {
                l.t("Редактировать", "Edit")
            } else {
                l.t("Просмотр", "Preview")
            };
            actions = actions.child(secondary("material-preview", label).when(enabled, |d| {
                d.on_click(cx.listener(|app, _, win, cx| {
                    if let Some(Dialog::Editor(form)) = &mut app.objects.dialog
                        && let Some(s) = &mut form.material
                    {
                        s.preview = !s.preview;
                        if s.preview {
                            app.focus.focus(win, cx);
                        } else {
                            s.editor.focus_handle(cx).focus(win, cx)
                        }
                        cx.notify()
                    }
                }))
            }));
        }
        let cancel = if dirty {
            l.t("Отменить правки", "Discard changes")
        } else {
            l.t("Закрыть", "Close")
        };
        actions = actions.child(secondary("material-discard", cancel).when(enabled, |d| {
            d.on_click(cx.listener(|app, _, win, cx| {
                app.close_material(true, cx);
                app.focus.focus(win, cx);
            }))
        }));
        if editable {
            let label = l.t("Сохранить", "Save");
            actions = actions.child(
                p.primary(p.control("material-save", label), enabled && dirty)
                    .h(px(36.))
                    .px(px(12.))
                    .child(label)
                    .when(enabled && dirty, |el| {
                        el.on_click(cx.listener(|app, _, _, cx| app.save_material(cx)))
                    }),
            );
        }
        panel.child(self.appearance.observe("material-actions", actions))
    }
}
