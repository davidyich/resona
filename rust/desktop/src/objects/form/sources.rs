use super::*;
use resona_library::{Segment, objects::Group};

fn source_segment<'a>(segments: &'a [Segment], topic: &Value) -> Option<&'a Segment> {
    let channel = topic["channel"].as_str();
    if channel.is_none() && (topic["origin"] == "manual" || topic["noteQuote"].is_string()) {
        return None;
    }
    let at = topic["at"].as_f64()?;
    segment_index(segments, at, channel).and_then(|i| segments.get(i))
}

fn source_label(count: usize, lang: Language) -> String {
    if count == 1 {
        return lang.t("Источник", "Source").to_owned();
    }
    let noun = match (count % 100, count % 10) {
        (11..=14, _) => "источников",
        (_, 1) => "источник",
        (_, 2..=4) => "источника",
        _ => "источников",
    };
    format!("{count} {}", lang.t(noun, "sources"))
}

impl Form {
    fn dirty(&self, cx: &App) -> bool {
        let old = self
            .original
            .as_ref()
            .map(|t| &t.topic)
            .unwrap_or(&Value::Null);
        let names = list(&old["aliases"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        self.title.read(cx).value() != string(&old["title"])
            || self.description.read(cx).value() != string(&old["description"])
            || self.aliases.read(cx).value() != names
            || self.url.read(cx).value() != string(&old["url"])
            || !self.custom_name.read(cx).value().is_empty()
            || !self.type_description.read(cx).value().is_empty()
            || !self.relations.unlinked.is_empty()
            || self
                .relations
                .related
                .iter()
                .map(String::as_str)
                .ne(list(&old["related"]).iter().filter_map(Value::as_str))
            || (self.original.is_some() && self.kind != topic_type_key(old))
    }
    pub(super) fn blocked(&self, cx: &App) -> bool {
        self.navigation_blocked && self.dirty(cx)
    }
}

impl Resona {
    pub(in crate::objects) fn can_leave_form(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(Dialog::Editor(edit)) = &mut self.objects.dialog
            && (edit.dirty(cx) || edit.material.is_some())
        {
            edit.navigation_blocked = true;
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn source_button(
        &self,
        count: usize,
        expanded: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let label = source_label(count, self.lang);
        p.secondary_button("object-sources-toggle", label.clone())
            .h(px(36.))
            .px(px(10.))
            .aria_expanded(expanded)
            .child(
                icon(
                    if expanded {
                        include_bytes!("../../../art/ChevronUp.svg")
                    } else {
                        include_bytes!("../../../art/ChevronDown.svg")
                    },
                    14.,
                )
                .text_color(p.muted),
            )
            .child(label)
            .on_click(cx.listener(|app, _, _, cx| {
                if let Some(Dialog::Editor(edit)) = &mut app.objects.dialog {
                    edit.sources_expanded = !edit.sources_expanded;
                    cx.notify()
                }
            }))
    }

    pub(super) fn object_sources(
        &self,
        edit: &Form,
        current: Option<&Group<'_>>,
        cx: &Context<Self>,
    ) -> (usize, Option<Div>) {
        let p = self.palette;
        let l = self.lang;
        let panel = || {
            div()
                .id("object-sources")
                .role(Role::Group)
                .aria_label(l.t("Источники", "Sources"))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(8.))
        };
        let item = || {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(p.panel)
                .text_size(px(13.))
                .line_height(px(18.))
        };
        let text = |value: String| div().text_color(p.muted).child(value);
        if let Some(r) = &edit.recording
            && let Some(entry) = self.profile.library.get(&r.id)
        {
            if !edit.sources_expanded {
                return (1, None);
            }
            let mut row = item().child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(entry.title.clone()),
            );
            if let Some(segment) = r.index.and_then(|i| entry.segments.get(i)) {
                let speaker = crate::player::channel_name(entry, segment.channel == "mic", l);
                row = row
                    .child(text(format!(
                        "{} · {}",
                        crate::player::time(segment.start),
                        speaker
                    )))
                    .child(text(segment.text.clone()));
            }
            return (1, Some(div().child(panel().child(row))));
        }
        let Some(group) = current else {
            return (0, None);
        };
        let mut sources = group
            .occurrences
            .iter()
            .filter(|o| extra(o.entry, "objectRecord") != true)
            .collect::<Vec<_>>();
        let count = sources.len();
        if count == 0 || !edit.sources_expanded {
            return (count, None);
        }
        sources.sort_by(|a, b| b.when.total_cmp(&a.when));
        let mut section = panel();
        for (i, o) in sources.into_iter().enumerate() {
            let entry = o.entry.id.clone();
            let source = o.to_topic();
            let channel = source["channel"].as_str().map(str::to_owned);
            let evidence = list(&source["evidence"]);
            let at = source_time(&source, o.entry);
            let mut header = div().flex().items_center().gap(px(6.)).flex_none().child(
                p.button(("source", i), o.entry.title.clone())
                    .flex_1()
                    .justify_start()
                    .min_w_0()
                    .h(px(34.))
                    .px(px(8.))
                    .child(icon(icons::OPEN, 14.).text_color(p.muted))
                    .child(div().flex_1().truncate().child(o.entry.title.clone()))
                    .when_some(
                        at.filter(|_| {
                            evidence.is_empty()
                                && source["channel"].is_string()
                                && o.entry.kind != "dictation"
                        }),
                        |d, at| d.child(text(crate::player::time(at))),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.show_source(entry.clone(), at, channel.as_deref(), cx)
                    })),
            );
            if o.reference {
                let entry = o.entry.id.clone();
                let rev = o.entry.updated_at;
                let id = o.id().to_owned();
                header = header.child(
                    p.button(("unlink", i), l.t("Отвязать", "Unlink"))
                        .size(px(34.))
                        .child(icon(icons::UNLINK, 15.).text_color(p.muted))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if !app.can_leave_form(cx) {
                                return;
                            }
                            if let Err(e) = app.profile.library.link_object(&entry, rev, &id, false)
                            {
                                app.object_error(e)
                            }
                            cx.notify()
                        })),
                );
            }
            let mut row = item().child(header);
            if !o.reference
                && edit
                    .original
                    .as_ref()
                    .is_some_and(|t| t.entry != o.entry.id || t.id() != o.id())
            {
                let target = Target::new(o.entry, o.topic);
                let name = string(&o.topic["title"]).to_owned();
                row =
                    row.child(
                        p.button(("source-mention", i), name.clone())
                            .h(px(32.))
                            .px(px(10.))
                            .justify_start()
                            .child(name)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.inspect_object(target.clone(), cx)
                            })),
                    );
            }
            if let Some(name) = source["file"]["name"].as_str() {
                row = row.child(text(name.to_owned()));
            }
            if evidence.is_empty()
                && let Some(segment) = source_segment(&o.entry.segments, &source)
            {
                row = row.child(text(segment.text.clone()));
            }
            if let Some(quote) = source["noteQuote"].as_str() {
                row = row.child(text(format!(
                    "{} · {quote}",
                    l.t("Из заметок во время записи", "From recording notes")
                )));
            }
            for (j, ev) in evidence.iter().enumerate() {
                let entry = o.entry.id.clone();
                let at = ev["at"].as_f64().filter(|_| o.entry.kind != "dictation");
                let channel = ev["channel"].as_str().map(str::to_owned);
                let quote = string(&ev["quote"]).to_owned();
                row = row.child(
                    p.button(("quote", i * 10 + j), quote.clone())
                        .justify_start()
                        .px(px(10.))
                        .py(px(6.))
                        .flex_none()
                        .text_color(p.muted)
                        .when_some(at, |d, at| d.child(crate::player::time(at)))
                        .child(quote)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.show_source(entry.clone(), at, channel.as_deref(), cx)
                        })),
                );
            }
            section = section.child(row);
        }
        (count, Some(div().child(section)))
    }
}
