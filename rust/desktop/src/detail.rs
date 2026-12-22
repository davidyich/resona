use crate::{
    Resona,
    inline::Field,
    recordings::{date_time, preview},
    style::icon,
};
use gpui::{prelude::*, *};
use resona_library::Entry;

#[cfg(all(test, windows, feature = "gpu-probe"))]
mod render_test;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Transcript,
    Note,
    Tasks,
}

pub(crate) fn is_summary(entry: &Entry) -> bool {
    ["dayKey", "digestKey"].iter().any(|key| {
        entry
            .extra
            .get(*key)
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
    })
}

fn sections(entry: &Entry, auto_index: bool) -> &'static [Tab] {
    use Tab::*;
    if is_summary(entry) {
        &[Note, Tasks]
    } else if entry.kind != "dictation"
        && (auto_index
            || entry
                .extra
                .get("analysisSummary")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty()))
    {
        &[Note, Transcript, Tasks]
    } else {
        &[Transcript, Note, Tasks]
    }
}

fn empty_transcript(entry: &Entry, l: crate::Language) -> &'static str {
    if matches!(
        entry.status.as_str(),
        "processing" | "recording" | "importing"
    ) {
        l.t(
            "Расшифровка появится после обработки.",
            "The transcript will appear after processing.",
        )
    } else {
        l.t("Расшифровки пока нет.", "No transcript yet.")
    }
}

#[derive(Default)]
pub struct Reader {
    id: String,
    revision: u64,
    paragraphs: Vec<crate::transcript::Paragraph>,
    pub(crate) list: Option<ListState>,
    selected: Option<usize>,
}

impl Reader {
    #[cfg(all(test, windows))]
    pub fn selection(&self) -> Option<(usize, &ListState)> {
        Some((self.selected?, self.list.as_ref()?))
    }

    pub fn prepare(&mut self, entry: &Entry, revision: u64) {
        let changed = self.id != entry.id;
        if !changed && self.revision == revision {
            return;
        }
        let groups = crate::transcript::paragraphs(&entry.segments);
        let count = groups.len() + 1;
        if changed || self.list.is_none() {
            self.selected = None;
            self.list = Some(
                ListState::new(count, ListAlignment::Top, px(240.))
                    .with_uniform_item_height(px(72.)),
            );
        } else if let Some(list) = &self.list {
            if list.item_count() == count {
                list.remeasure_items(0..count);
            } else {
                let top = list.logical_scroll_top();
                list.reset_with_uniform_height(count, px(72.));
                list.scroll_to(top);
            }
        }
        self.id.clone_from(&entry.id);
        self.revision = revision;
        self.paragraphs = groups;
    }

    fn select(&mut self, segment: usize, reveal: Option<Pixels>) {
        self.selected = Some(segment);
        if let Some(bottom_inset) = reveal
            && let Some(list) = &self.list
        {
            let item_ix = 1 + self.paragraphs.partition_point(|p| p.rows.end <= segment);
            let area = list.viewport_bounds();
            let visible = list.bounds_for_item(item_ix).is_some_and(|b| {
                b.top() >= area.top() + px(crate::workspace::TOOLBAR_OVERLAP)
                    && b.bottom() <= area.bottom() - bottom_inset
            });
            if !visible {
                list.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: -px(crate::workspace::TOOLBAR_OVERLAP),
                });
            }
        }
    }
}

impl Resona {
    pub(crate) fn initial_tab(&self, entry: &Entry) -> Tab {
        if (entry.kind == "note" && entry.tracks.is_empty())
            || (entry.segments.is_empty()
                && (!entry.notes.is_empty()
                    || entry
                        .recording_notes
                        .as_deref()
                        .is_some_and(|s| !s.is_empty())))
        {
            Tab::Note
        } else {
            sections(entry, self.profile.library.settings()["autoIndex"] == true)[0]
        }
    }

    pub fn focus_segment(&mut self, at: f64, channel: Option<&str>, cx: &mut Context<Self>) {
        let Some(entry) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        else {
            return;
        };
        let Some(ix) = crate::objects::segment_index(&entry.segments, at, channel) else {
            return;
        };
        self.tab = Tab::Transcript;
        self.reader.prepare(entry, self.profile.library.revision());
        self.reader.select(ix, Some(self.dock_end_inset()));
        self.editing = None;
        cx.notify();
    }

    pub fn detail(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        if entry.kind != "dictation"
            && self.tab == Tab::Transcript
            && let Some(state) = self.reader.list.clone()
        {
            let app = cx.weak_entity();
            let rows = list(state, move |ix, _, cx| {
                app.update(cx, |app, cx| {
                    let Some(entry) = app.profile.library.get(&app.reader.id) else {
                        return div();
                    };
                    if ix == 0 {
                        return app
                            .detail_body(entry, cx)
                            .pt(px(12. + crate::workspace::TOOLBAR_OVERLAP));
                    }
                    app.transcript_row(entry, ix - 1, cx)
                })
                .unwrap_or_else(|_| div())
                .into_any_element()
            })
            .size_full();
            return div().size_full().child(rows);
        }
        self.detail_body(entry, cx)
    }

    fn transcript_row(&self, entry: &Entry, ix: usize, cx: &Context<Self>) -> Div {
        let Some(paragraph) = self.reader.paragraphs.get(ix) else {
            return div();
        };
        let i = paragraph.rows.start;
        let segment = &entry.segments[i];
        let at = segment.start;
        let mic = segment.channel == "mic";
        let p = self.palette;
        let l = self.lang;
        let source = if mic {
            include_bytes!("../art/Mic.svg").as_slice()
        } else {
            include_bytes!("../art/Monitor.svg").as_slice()
        };
        let label = crate::player::channel_name(entry, mic, l);
        let selected = self
            .reader
            .selected
            .is_some_and(|ix| paragraph.rows.contains(&ix));
        let stamp = crate::player::time(at);
        let action = format!("{} {stamp}", l.t("К реплике на", "Go to segment at"));
        div()
            .px(px(3.) + (self.main_width() - px(20.)) * 0.039)
            .when(ix + 1 == self.reader.paragraphs.len(), |el| {
                el.pb(self.dock_end_inset() + px(22.))
            })
            .child(
                div()
                    .group("transcript-row")
                    .p(px(7.))
                    .flex()
                    .gap(px(12.))
                    .items_start()
                    .when(selected, |el| el.rounded(px(9.)).bg(p.accent.opacity(0.09)))
                    .child(
                        p.button(("stamp", i), action)
                            .min_w(px(40.))
                            .flex_none()
                            .h(px(28.))
                            .px(px(5.))
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .font_weight(FontWeight::MEDIUM)
                            .child(stamp)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.reader.select(i, None);
                                app.seek_player(at, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .h(px(28.))
                                    .items_center()
                                    .gap(px(5.))
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(icon(source, 13.).text_color(if mic {
                                        p.muted
                                    } else if p.ink.l > 0.5 {
                                        rgb(0xf6c486).into()
                                    } else {
                                        rgb(0x725b43).into()
                                    }))
                                    .child(label),
                            )
                            .child(self.inline_text(
                                entry,
                                Field::Speech(paragraph.rows.clone()),
                                paragraph.text.clone(),
                                cx,
                            )),
                    )
                    .child(self.segment_actions(entry, i, cx)),
            )
    }

    fn detail_body(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        if entry.kind == "dictation" {
            return self
                .dictation_card(entry, None, cx)
                .pb(self.dock_end_inset() + px(22.));
        }
        let p = self.palette;
        let l = self.lang;
        let (day, time) = date_time(entry, l);
        let show_objects = self.profile.library.settings()["showObjects"] == true
            || entry
                .objects
                .iter()
                .any(|o| matches!(o["type"].as_str(), Some("file" | "link")));
        let options = sections(entry, self.profile.library.settings()["autoIndex"] == true);
        let nav = div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap(px(3.))
            .children(options.iter().map(|&tab| {
                let (id, label) = match tab {
                    Tab::Transcript => ("transcript", l.t("Расшифровка", "Transcript")),
                    Tab::Note if is_summary(entry) => ("note", l.t("Содержание", "Content")),
                    Tab::Note => ("note", l.t("Заметка", "Note")),
                    Tab::Tasks if show_objects => ("tasks", l.t("Объекты", "Objects")),
                    Tab::Tasks => ("tasks", l.t("Задачи", "Tasks")),
                };
                p.tab(id, label, tab == self.tab)
                    .h(px(34.))
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(14.))
                    .px(px(9.))
                    .when(tab == Tab::Tasks, |el| {
                        el.children(self.review_badge(entry))
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.tab == tab || !app.commit_inline(cx) || !app.flush_note(cx) {
                            return;
                        }
                        app.tab = tab;
                        app.editing = None;
                        cx.notify();
                    }))
            }));
        let nav = self
            .appearance
            .observe("recording-tabs", nav)
            .id("recording-sections")
            .role(Role::Navigation)
            .aria_label(l.t("Разделы записи", "Recording sections"));
        let tabs = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .mt(px(21.))
            .mb(px(match self.tab {
                Tab::Transcript => 14.,
                Tab::Note => 13.,
                Tab::Tasks => 13.,
            }))
            .child(nav)
            .when(self.tab == Tab::Tasks, |row| {
                row.child(self.recording_object_add(entry, cx))
            })
            .when(self.tab != Tab::Tasks, |row| {
                row.children(self.note_tools(entry, cx))
            });
        let body = div()
            .pt(px(12.))
            .px(px(10.) + (self.main_width() - px(20.)) * 0.039)
            .when(
                self.tab != Tab::Transcript || entry.segments.is_empty(),
                |el| el.pb(self.dock_end_inset() + px(22.)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.))
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(self.kind(entry))
                    .children(self.import_badge(entry))
                    .children(self.return_to_object(entry, cx))
                    .child(self.date_button(entry, format!("{day} · {time}"), cx))
                    .child(div().flex_1())
                    .when(!entry.tracks.is_empty(), |el| {
                        el.child(self.asr_action(entry, self.profile.size.width < px(825.), cx))
                    })
                    .child(self.analysis_button(entry, cx))
                    .child(self.delete_button(entry, cx)),
            )
            .child(self.inline_text(entry, Field::Title, entry.title.clone(), cx))
            .child(self.inline_text(entry, Field::Description, preview(entry), cx))
            .children(self.transport.clone())
            .children(self.missing_audio(entry))
            .child(self.appearance.observe("recording-sections", tabs));
        match self.tab {
            Tab::Note => {
                let body = if let Some(text) = entry
                    .recording_notes
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let refs = self.note_references(&entry.id);
                    let mentions = entry
                        .extra
                        .get("recordingMentions")
                        .unwrap_or(&serde_json::Value::Null);
                    let copy = text.to_owned();
                    body.child(
                        div()
                            .flex()
                            .w_full()
                            .items_start()
                            .gap(px(8.))
                            .p(px(14.))
                            .pl(px(16.))
                            .rounded(px(14.))
                            .bg(p.panel)
                            .mb(px(12.))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .mt(px(4.))
                                            .mb(px(8.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(l.t(
                                                "Заметки во время записи",
                                                "Notes taken during recording",
                                            )),
                                    )
                                    .child(crate::markdown::recording(
                                        text,
                                        mentions,
                                        p,
                                        &refs,
                                        cx.listener(Self::follow_reference),
                                    )),
                            )
                            .child(
                                p.button("copy-recording-notes", l.t("Скопировать", "Copy"))
                                    .size(px(34.))
                                    .child(
                                        crate::style::icon(include_bytes!("../art/Copy.svg"), 16.)
                                            .text_color(p.muted),
                                    )
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ))
                                    }),
                            ),
                    )
                } else {
                    body
                };
                let panel = div()
                    .w_full()
                    .rounded(px(14.))
                    .bg(p.panel)
                    .p(px(3.))
                    .pb(px(11.));
                let panel = if let Some(editor) = self.note_field(entry) {
                    panel.child(
                        div()
                            .w_full()
                            .text_size(px(16.))
                            .line_height(px(26.))
                            .child(editor.clone()),
                    )
                } else {
                    panel.child(if entry.notes.is_empty() {
                        div()
                            .text_color(p.muted)
                            .child(l.t("Заметка пока пуста", "This note is empty"))
                    } else if entry.notes.contains("#resona-") {
                        crate::markdown::linked(
                            &entry.notes,
                            p,
                            &self.note_references(&entry.id),
                            cx.listener(Self::follow_reference),
                        )
                    } else {
                        crate::markdown::view(&entry.notes, p)
                    })
                };
                body.child(panel.child(self.note_footer(entry, cx)))
            }
            Tab::Transcript => body.when(entry.segments.is_empty(), |body| {
                body.child(
                    div()
                        .py(px(20.))
                        .text_color(p.muted)
                        .child(empty_transcript(entry, l)),
                )
            }),
            Tab::Tasks => body
                .child(self.recording_objects(entry, cx))
                .children(self.review_list(cx)),
        }
    }
}
