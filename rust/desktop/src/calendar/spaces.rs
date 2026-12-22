use super::{date_time, day_offset, occurrences, period, recurrence::tag_sources};
use crate::{Page, Resona};
use gpui::{prelude::*, *};
use jiff::{Zoned, civil::Date};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

pub(super) fn clean_tag(raw: &str) -> String {
    let normalized = raw.nfkc().collect::<String>();
    normalized
        .trim_start_matches(|c: char| c == '#' || c.is_whitespace())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn unique_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.into_iter()
        .map(clean_tag)
        .filter(|tag| !tag.is_empty() && seen.insert(tag.to_lowercase()))
        .collect()
}

fn stored_tags(event: &Value) -> impl Iterator<Item = &str> {
    event["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(super) fn tag_override(event: &Value, instance: Option<Date>) -> Option<&Value> {
    let edit = event
        .get("exceptions")?
        .get(instance?.to_string().as_str())?;
    edit["tags"].is_array().then_some(edit)
}

pub(super) fn event_tags(event: &Value, instance: Option<Date>) -> Vec<String> {
    unique_tags(stored_tags(tag_override(event, instance).unwrap_or(event)))
}

impl Resona {
    pub(crate) fn space_event_tags(&self) -> Vec<String> {
        if !self.visible_pages().contains(&Page::Calendar) {
            return Vec::new();
        }
        let tz = jiff::tz::TimeZone::system();
        let mut tags = unique_tags(
            self.calendar_events()
                .iter()
                .flat_map(|event| tag_sources(event, &tz))
                .flat_map(stored_tags),
        );
        tags.sort_by_cached_key(|tag| tag.to_lowercase());
        tags
    }

    pub(crate) fn space_agenda(&self, tags: &[String], cx: &Context<Self>) -> Option<Div> {
        if !self.visible_pages().contains(&Page::Calendar) {
            return None;
        }
        let now = Zoned::now();
        let today = now.date();
        let tz = now.time_zone();
        let events = self.calendar_events();
        let mut items = occurrences(events, tz, today, day_offset(today, 8));
        if items.is_empty() {
            return None;
        }
        if !tags.is_empty() {
            let keys: HashSet<_> = tags
                .iter()
                .map(|tag| clean_tag(tag).to_lowercase())
                .filter(|tag| !tag.is_empty())
                .collect();
            let sources: HashMap<_, _> = events
                .iter()
                .filter_map(|event| Some((event["id"].as_str()?, event)))
                .collect();
            items.retain(|item| {
                sources.get(item.id.as_str()).is_some_and(|event| {
                    stored_tags(tag_override(event, item.instance).unwrap_or(event))
                        .any(|tag| keys.contains(&clean_tag(tag).to_lowercase()))
                })
            });
        }
        if items.is_empty() {
            return None;
        }
        items.sort_by_key(|item| (item.start, item.end));
        let p = self.palette;
        let l = self.lang;
        let mut seen = HashSet::new();
        let row = div()
            .id(SharedString::from(format!("space-agenda:{tags:?}")))
            .flex()
            .w_full()
            .min_w_0()
            .gap(px(6.))
            .overflow_x_scroll()
            .children(items.into_iter().filter_map(|item| {
                let id = format!("{}:{:?}", item.id, item.instance);
                if !seen.insert(id.clone()) {
                    return None;
                }
                let start = date_time(tz, item.start)?;
                let day = today.max(start.date());
                let date = if day == today {
                    l.t("Сегодня", "Today").to_owned()
                } else {
                    period(day, day, today, l, true)
                };
                let when = if day == start.date() {
                    format!("{date} {}", start.strftime("%H:%M"))
                } else {
                    format!("{date} · {}", l.t("Продолжается", "Ongoing"))
                };
                let label = format!("{} · {when}", item.title);
                Some(
                    p.button(SharedString::from(id), label.clone())
                        .h(px(34.))
                        .max_w(px(280.))
                        .flex_none()
                        .px(px(9.))
                        .bg(p.ink.opacity(0.06))
                        .tooltip(crate::appearance::hint(label, p))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(when),
                        )
                        .child(div().min_w_0().truncate().child(item.title.clone()))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if !app.visible_pages().contains(&Page::Calendar) {
                                return;
                            }
                            app.show_day(day, cx);
                            if app.page == Page::Calendar {
                                app.calendar.reveal_event.set(Some(item.start));
                                app.open_calendar_event(Some(&item), win, cx);
                            }
                        })),
                )
            }));
        Some(div().flex_none().min_w_0().w_full().child(row))
    }
}
