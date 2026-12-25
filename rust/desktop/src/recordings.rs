use crate::{
    Resona,
    detail::is_summary,
    scrollbar::MainScroll,
    style::{Language, icon},
    workspace::{Filter, Page},
};
use gpui::{prelude::*, *};
use jiff::{Timestamp, Zoned, tz::TimeZone};
use regex::Regex;
use resona_library::Entry;
use std::sync::LazyLock;
mod menu;
#[cfg(all(test, windows))]
mod render_test;

pub fn date_time(entry: &Entry, l: Language) -> (String, String) {
    let Ok(timestamp) = Timestamp::from_millisecond(entry.created_at) else {
        return (String::new(), String::new());
    };
    let date = timestamp.to_zoned(TimeZone::system());
    let today = Zoned::now();
    let month = usize::try_from(date.month() - 1).unwrap_or_default();
    let year = date.year();
    let day = date.day();
    let title = if today.date() == date.date() {
        l.t("Сегодня", "Today").into()
    } else {
        match l {
            Language::Ru => {
                let name = [
                    "января",
                    "февраля",
                    "марта",
                    "апреля",
                    "мая",
                    "июня",
                    "июля",
                    "августа",
                    "сентября",
                    "октября",
                    "ноября",
                    "декабря",
                ][month];
                if year == today.year() {
                    format!("{day} {name}")
                } else {
                    format!("{day} {name} {year} г.")
                }
            }
            Language::En => {
                let name = date.strftime("%B");
                if year == today.year() {
                    format!("{name} {day}")
                } else {
                    format!("{name} {day}, {year}")
                }
            }
        }
    };
    (title, date.strftime("%H:%M").to_string())
}

pub fn preview(entry: &Entry) -> String {
    if let Some(text) = &entry.description {
        return text.clone();
    }
    let text = [
        entry
            .extra
            .get("analysisSummary")
            .and_then(|value| value.as_str()),
        Some(entry.notes.as_str()),
        entry.recording_notes.as_deref(),
    ]
    .into_iter()
    .flatten()
    .find(|text| !text.is_empty())
    .map(str::to_owned)
    .unwrap_or_else(|| {
        entry
            .segments
            .iter()
            .take(3)
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    });
    static STRIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?ms)```.*?```|^\s*(?:#{1,6}\s|\|?\s*:?-{3,})[^\n]*|^\s*(?:>\s*|[-*+]\s+(?:\[[ xX]\]\s*)?|\d+\.\s+)|[*_`~|]").expect("constant markdown pattern")
    });
    static LINKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("constant link pattern"));
    let plain = STRIP
        .replace_all(&LINKS.replace_all(&text, "$1"), "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if plain.encode_utf16().count() <= 280 {
        return plain;
    }
    let mut length = 0;
    let cut = plain
        .chars()
        .take_while(|c| {
            length += c.len_utf16();
            length < 280
        })
        .collect::<String>();
    let short = cut
        .rsplit_once(' ')
        .map(|(before, _)| before)
        .filter(|s| s.encode_utf16().count() > 182)
        .unwrap_or(&cut);
    format!("{}…", short.trim_end())
}

impl Filter {
    fn kind(entry: &Entry) -> Self {
        if is_summary(entry) {
            Self::Summary
        } else if entry.kind == "meeting" {
            Self::Meeting
        } else {
            Self::Note
        }
    }
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::All => l.t("Все", "All"),
            Self::Meeting => l.t("Встречи", "Meetings"),
            Self::Note => l.t("Заметки", "Notes"),
            Self::Summary => l.t("Выжимки", "Summaries"),
        }
    }
}

#[derive(PartialEq, Eq)]
struct CatalogKey {
    page: Page,
    filter: Filter,
    root: std::path::PathBuf,
    revision: u64,
    language: Language,
}

#[derive(Default)]
pub struct Catalog {
    menu: Option<menu::Menu>,
    key: Option<CatalogKey>,
    rows: Vec<String>,
    options: Vec<Filter>,
    pub(crate) state: Option<ListState>,
}

impl Resona {
    // Keep the requested All filter for when another kind appears, but use
    // the visible tab for actions on the current catalog.
    pub(crate) fn recording_filter(&self) -> Filter {
        match self.catalog.options.as_slice() {
            [only] => *only,
            _ => self.filter,
        }
    }

    pub fn recording_back_label(&self) -> Option<&'static str> {
        let effective = self.recording_filter();
        (effective != Filter::All).then(|| effective.label(self.lang))
    }

    pub fn reset_row_menu(&mut self) {
        if self.current.is_some()
            || self.page != Page::Library
            || self.catalog.menu.as_ref().is_some_and(|_| {
                self.catalog.key.as_ref().is_none_or(|key| {
                    key.revision != self.profile.library.revision()
                        || key.root != self.profile.library.root()
                })
            })
        {
            self.catalog.menu = None;
        }
    }

    fn filters(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let options = &self.catalog.options;
        let selected = options
            .iter()
            .position(|f| *f == self.recording_filter())
            .unwrap_or(0);
        let group = self.segments("filter", options.len(), selected, cx);
        let filters = group
            .row(8.)
            .children(options.iter().copied().enumerate().map(|(i, f)| {
                let label = f.label(l);
                group
                    .button(i, label, |app, next, cx| {
                        if let Some(&f) = app.catalog.options.get(next) {
                            app.filter = f;
                            cx.notify();
                        }
                    })
                    .w(px(match (narrow, l) {
                        (true, Language::Ru) => 70.,
                        (true, Language::En) => 74.5,
                        (false, Language::Ru) => 79.,
                        (false, Language::En) => 83.,
                    }))
            }));
        let filters = self.appearance.observe("recording-filters", filters);
        div()
            .flex()
            .justify_between()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .mb(px(16.))
            .when(!options.is_empty(), |el| el.child(filters))
            .children(self.import_button(false, cx))
    }

    pub fn kind(&self, entry: &Entry) -> Div {
        let l = self.lang;
        let dark = self.palette.bg.l < 0.5;
        let (glyph, title, color) = match entry.kind.as_str() {
            _ if Filter::kind(entry) == Filter::Summary => (
                include_bytes!("../art/ClipboardList.svg").as_slice(),
                if entry
                    .extra
                    .get("digestKey")
                    .and_then(|v| v.as_str())
                    .is_some_and(|key| key.starts_with("weekly/"))
                {
                    l.t("Итоги недели", "Weekly summary")
                } else {
                    l.t("Итоги дня", "Daily summary")
                },
                self.palette.accent,
            ),
            "meeting" => (
                include_bytes!("../art/Video.svg").as_slice(),
                l.t("Встреча", "Meeting"),
                rgb(crate::appearance::accent_tone(
                    self.profile.library.settings(),
                ))
                .into(),
            ),
            "dictation" => (
                include_bytes!("../art/AudioLines.svg").as_slice(),
                l.t("Диктовка", "Dictation"),
                rgb(if dark { 0xc3adff } else { 0x7549ba }).into(),
            ),
            _ => (
                include_bytes!("../art/Mic.svg").as_slice(),
                l.t("Заметка", "Note"),
                rgb(if dark { 0x80dcaa } else { 0x147047 }).into(),
            ),
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(icon(glyph, 15.).text_color(color))
            .child(title)
    }

    fn row_status(&self, entry: &Entry) -> Option<String> {
        let l = self.lang;
        let status = match entry.status.as_str() {
            "recording" => l.t("Идёт запись", "Recording"),
            "importing" => l.t("Импортируем звук…", "Importing audio…"),
            "processing" => {
                if let Some(percent) = self.transcription_percent(&entry.id) {
                    return Some(format!(
                        "{} · {percent}%",
                        l.t("Расшифровка", "Transcribing")
                    ));
                }
                l.t("Расшифровываем…", "Transcribing…")
            }
            "failed" if crate::speech::no_speech_detected(entry) => {
                l.t("Речь не найдена", "No speech detected")
            }
            "failed" => l.t("Ошибка обработки", "Processing failed"),
            "pending" => l.t("Ожидает расшифровки", "Awaiting transcription"),
            _ => return None,
        };
        Some(status.to_owned())
    }

    fn row_details(&self, entry: &Entry) -> String {
        let l = self.lang;
        let sources = entry
            .extra
            .get("summarySources")
            .and_then(|value| value.as_array())
            .filter(|sources| !sources.is_empty())
            .map(|sources| format!("{} · {}", l.t("Встреч", "Meetings"), sources.len()));
        let conflict = entry
            .extra
            .get("syncConflictOf")
            .is_some_and(|value| value.is_string())
            .then(|| l.t("Вторая версия", "Conflict copy").to_owned());
        [sources, conflict, self.row_status(entry)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn row_metadata(&self, entry: &Entry, time: String, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let details = self.row_details(entry);
        let row = div()
            .flex()
            .items_center()
            .min_h(px(32.))
            .gap(px(if self.main_width() < px(620.) {
                9.
            } else {
                14.
            }))
            .text_size(px(13.))
            .line_height(px(20.))
            .font_features(crate::style::tabular_numbers())
            .text_color(p.muted)
            .whitespace_nowrap()
            .children(self.row_player(entry, cx))
            .child(div().flex_none().child(time))
            .child(
                self.kind(entry)
                    .flex_none()
                    .children(self.import_badge(entry)),
            )
            .children(
                self.review_button(entry, cx)
                    .map(|button| button.h(px(32.)).gap(px(4.))),
            )
            .when(!details.is_empty(), |row| {
                row.child(
                    div()
                        .id("recording-meta-details")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .tooltip(crate::appearance::hint(details.clone(), p))
                        .aria_label(details.clone())
                        .child(details),
                )
            })
            .child(self.row_actions(entry, cx));
        self.appearance.observe("recording-metadata", row)
    }

    fn row(&self, entry: &Entry, time: String, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let description = preview(entry);
        let id = entry.id.clone();
        let initial = self.initial_tab(entry);
        let open = p
            .control(SharedString::from(id.clone()), entry.title.clone())
            .flex_col()
            .items_start()
            .justify_start()
            .gap(px(6.))
            .w_full()
            .min_w_0()
            .text_size(px(14.))
            .line_height(px(22.))
            .hover(|style| style.text_color(p.accent).bg(transparent_black()))
            .child(
                div()
                    .w_full()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.title.clone()),
            )
            .when(!description.is_empty(), |el| {
                let preview = div()
                    .w_full()
                    .max_h(px(44.))
                    .truncate()
                    .whitespace_normal()
                    .line_clamp(2)
                    .text_color(p.muted)
                    .child(description);
                #[cfg(all(test, windows))]
                let preview = self
                    .appearance
                    .observe("recording-preview", div().w_full().child(preview));
                el.child(preview)
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                app.current = Some(id.clone());
                app.tab = initial;
                cx.notify();
            }));
        div()
            .group("recording")
            .flex()
            .flex_col()
            .pt(px(13.))
            .pb(px(23.))
            .gap(px(12.))
            .child(open)
            .child(self.row_metadata(entry, time, cx))
    }

    pub(crate) fn prepare_catalog(&mut self) {
        let library = &self.profile.library;
        let mut key = CatalogKey {
            page: self.page,
            filter: self.filter,
            root: library.root().to_path_buf(),
            revision: library.revision(),
            language: self.lang,
        };
        let catalog = &mut self.catalog;
        if catalog.key.as_ref() == Some(&key) {
            return;
        }
        let dictations = self.page == Page::Dictations;
        let entries = library
            .entries()
            .into_iter()
            .filter(|e| e.extra.get("objectRecord").is_none_or(|v| v == false))
            .filter(|e| {
                if dictations {
                    e.kind == "dictation" && e.status != "recording"
                } else {
                    e.kind != "dictation"
                }
            })
            .collect::<Vec<_>>();
        let mut options = [Filter::Meeting, Filter::Note, Filter::Summary]
            .into_iter()
            .filter(|kind| !dictations && entries.iter().any(|entry| Filter::kind(entry) == *kind))
            .collect::<Vec<_>>();
        if options.len() > 1 {
            options.insert(0, Filter::All)
        }
        if !options.contains(&key.filter) {
            key.filter = Filter::All;
            self.filter = Filter::All;
        }
        let rows: Vec<_> = entries
            .into_iter()
            .filter(|e| self.filter == Filter::All || Filter::kind(e) == self.filter)
            .map(|e| e.id.clone())
            .collect();
        let count = rows.len() + 1;
        if let Some(state) = &catalog.state
            && catalog.key.as_ref().is_some_and(|old| {
                old.page == key.page && old.filter == key.filter && old.root == key.root
            })
        {
            // Keep the first visible recording anchored if a sync or edit
            // inserts, moves or removes earlier recordings.
            let mut top = state.logical_scroll_top();
            if let Some(id) = top.item_ix.checked_sub(1).and_then(|i| catalog.rows.get(i)) {
                if let Some(ix) = rows.iter().position(|row| row == id) {
                    top.item_ix = ix + 1;
                } else {
                    top.item_ix = top.item_ix.min(rows.len());
                    top.offset_in_item = px(0.);
                }
            }
            state.reset_with_uniform_height(count, px(132.));
            state.scroll_to(top);
        } else {
            catalog.state = Some(
                ListState::new(count, ListAlignment::Top, px(320.))
                    .with_uniform_item_height(px(132.)),
            );
        }
        catalog.rows = rows;
        catalog.options = options;
        catalog.key = Some(key);
    }

    pub(crate) fn recordings(&mut self, width: Pixels, cx: &Context<Self>) -> (Div, MainScroll) {
        self.prepare_catalog();
        // An empty collection has no virtual rows. Lay out against the live
        // content viewport so the group follows resizing, zoom and the dock.
        if self.page == Page::Library && self.catalog.rows.is_empty() {
            let l = self.lang;
            let button = self.import_button(true, cx);
            let empty = self
                .appearance
                .observe("empty-recordings", crate::workspace::empty_state())
                .child(
                    div()
                        .max_w_full()
                        .text_size(px(18.))
                        .line_height(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.t(
                            "Здесь появятся ваши записи",
                            "Your recordings will appear here",
                        )),
                )
                .when(button.is_some(), |el| {
                    el.child(
                        div()
                            .text_color(self.palette.muted)
                            .text_size(px(13.))
                            .w(px(250.))
                            .max_w_full()
                            .child(l.t(
                                "Начните запись в боковом меню или перетащите сюда аудиофайл.",
                                "Record from the sidebar or drop an audio file here.",
                            )),
                    )
                })
                .children(button);
            let body = div()
                .flex()
                .flex_col()
                .min_h_full()
                .px(px(10.) + (width - px(20.)) * 0.039)
                .pb(self.dock_end_inset())
                .when_some(self.import_button(false, cx), |d, import| {
                    d.child(div().flex().flex_none().pt(px(12.)).child(import))
                })
                .child(empty);
            return (body, MainScroll::Document(None));
        }
        let state = self.catalog.state.clone().expect("prepared catalog");
        let app = cx.weak_entity();
        let body = div().size_full().child(
            list(state.clone(), move |ix, _, cx| {
                app.update(cx, |app, cx| app.catalog_item(ix, width, cx))
                    .unwrap_or_else(|_| div())
                    .into_any_element()
            })
            .size_full(),
        );
        (body, MainScroll::Virtual(Some(state)))
    }

    fn catalog_item(&self, ix: usize, width: Pixels, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let dictations = self.page == Page::Dictations;
        let mut body = div()
            .when(ix == self.catalog.rows.len(), |el| {
                el.pb(self.dock_end_inset() + px(22.))
            })
            .px(px(10.) + (width - px(20.)) * 0.039);
        if ix == 0 {
            body = body.pt(px(12. + crate::workspace::TOOLBAR_OVERLAP));
            if dictations {
                // The first row retains only the shared toolbar clearance.
                return body;
            }
            return body.child(self.filters(width < px(640.), cx));
        }
        let entry_at = |i| {
            self.catalog
                .rows
                .get(i)
                .and_then(|id: &String| self.profile.library.get(id))
        };
        let Some(entry) = entry_at(ix - 1) else {
            return body;
        };
        if dictations {
            return body.child(self.dictation_card(entry, Some(ix - 1), cx));
        }
        let (day, time) = date_time(entry, l);
        let same_day = ix
            .checked_sub(2)
            .and_then(entry_at)
            .is_some_and(|prev| date_time(prev, l).0 == day);
        if !same_day {
            body = body.child(div().pt(px(26.)).pb(px(8.)).text_color(p.muted).child(day));
        }
        body.child(self.row(entry, time, cx))
    }
}
