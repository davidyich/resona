use crate::{Filter, Page, Resona, detail, settings};
use gpui::*;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
enum SearchDestination {
    Entry,
    Timestamp(f64),
}

#[derive(Clone)]
struct Visit {
    page: Page,
    current: Option<String>,
    filter: Filter,
    query: String,
    settings: settings::Tab,
    detail: detail::Tab,
    results_top: ListOffset,
    search_destination: Option<SearchDestination>,
}

impl Visit {
    fn same_page(&self, other: &Self) -> bool {
        self.page == other.page
            && self.current == other.current
            && (self.page != Page::Library || self.filter == other.filter)
            && (self.page != Page::Search || self.query == other.query)
    }

    fn same_location(&self, other: &Self) -> bool {
        self.same_page(other)
            && self.search_destination == other.search_destination
            && (self.search_destination.is_none() || self.detail == other.detail)
    }

    fn is_results(&self) -> bool {
        self.page == Page::Search && self.current.is_none()
    }
}

#[derive(Default)]
pub struct History {
    root: PathBuf,
    present: Option<Visit>,
    previous: Vec<Visit>,
    next: Vec<Visit>,
}

impl Resona {
    pub(crate) fn navigation_root(cx: &Context<Self>) -> Div {
        div()
            .capture_key_down(cx.listener(Self::browser_key))
            // An occluding child excludes the root from the hover hit list.
            // GPUI routes a release to exactly one of these capture paths.
            .capture_any_mouse_up(cx.listener(Self::browser_mouse))
            .on_mouse_up_out(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(Self::browser_mouse),
            )
            .on_mouse_up_out(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(Self::browser_mouse),
            )
    }

    fn browser_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.phase != crate::setup::Phase::Library
            || self.capturing_shortcut()
            || event.prefer_character_input
        {
            return;
        }
        if matches!(key.key.as_str(), "л" | "Л")
            && (key.modifiers.control || key.modifiers.platform)
            && !key.modifiers.alt
            && self.windows.owns_library(win.window_handle().window_id())
        {
            // Reuse the library shortcut and its modal guards on layouts whose
            // keystroke reports a Cyrillic character for the physical K key.
            let mut event = event.clone();
            event.keystroke.key = "k".into();
            self.key(&event, win, cx);
            return;
        }
        let Some(direction) = browser_direction(key, cfg!(target_os = "macos")) else {
            return;
        };
        win.prevent_default();
        cx.stop_propagation();
        if !event.is_held {
            self.browser_navigation(direction == NavigationDirection::Forward, win, cx);
        }
    }

    fn browser_mouse(&mut self, event: &MouseUpEvent, win: &mut Window, cx: &mut Context<Self>) {
        if let MouseButton::Navigate(direction) = event.button {
            self.browser_navigation(direction == NavigationDirection::Forward, win, cx);
            cx.stop_propagation();
        }
    }

    fn browser_navigation(&mut self, forward: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.phase != crate::setup::Phase::Library
            || self.capturing_shortcut()
            || self.erase.open()
        {
            return;
        }
        if self.audio_sources_open() {
            if !forward {
                self.dismiss_audio_layer(win, cx);
            }
        } else if !self.windows.owns_library(win.window_handle().window_id()) {
            // A Back gesture on the recorder must never move the hidden library.
            return;
        } else if self.storage.open() {
            if !forward {
                self.storage.dismiss();
                cx.notify();
            }
        } else if self.schedule.open() {
            if !forward {
                self.schedule.back(win, cx);
            }
        } else if self.chat_sources_open() {
            if !forward {
                self.close_chat_sources(win, cx);
            }
        } else if self.objects.has_editor() {
            self.navigate_object(forward, win, cx);
        } else if self.tasks.has_editor() {
            if !forward {
                self.back_from_task(win, cx);
            }
        } else if !self.navigate_space_menu(forward, win, cx) {
            self.navigate(forward, win, cx);
        }
    }

    fn location(&self) -> Visit {
        let mut visit = Visit {
            page: self.page,
            current: self.current.clone(),
            filter: self.filter,
            query: self.find.query.clone(),
            settings: self.settings_tab,
            detail: self.tab,
            results_top: self.find.result_top(),
            search_destination: None,
        };
        if let Some(present) = &self.history.present
            && present.same_page(&visit)
        {
            visit.search_destination = present.search_destination;
        }
        visit
    }

    /// Keep a bounded, profile-local history even when an entry was opened
    /// indirectly from a search result, the calendar, or the assistant.
    pub fn observe_navigation(&mut self, cx: &mut Context<Self>) {
        let root = self.profile.library.root();
        if self.history.root != root {
            if self.history.present.is_some() {
                self.hits.clear();
                self.find = Default::default();
                self.search_open = false;
                self.search
                    .update(cx, |field, cx| field.set_value(String::new(), cx));
                self.chat.clear(cx);
                if self.page == Page::Search {
                    self.page = Page::Library;
                    self.current = None;
                }
            }
            self.history = History {
                root: root.to_owned(),
                ..History::default()
            };
        }
        let now = self.location();
        if self
            .history
            .present
            .as_ref()
            .is_some_and(|last| last.same_page(&now))
        {
            self.history.present = Some(now);
        } else {
            self.record_visit(now);
        }
    }

    pub(crate) fn record_search_destination(&mut self, at: Option<f64>) {
        let mut visit = self.location();
        visit.search_destination =
            Some(at.map_or(SearchDestination::Entry, SearchDestination::Timestamp));
        self.record_visit(visit);
    }

    fn record_visit(&mut self, now: Visit) {
        let history = &mut self.history;
        if let Some(mut last) = history.present.replace(now.clone())
            && !last.same_location(&now)
        {
            if last.is_results() && last.query == self.find.query {
                last.results_top = self.find.result_top();
            }
            if history.previous.len() == 64 {
                history.previous.remove(0);
            }
            history.previous.push(last);
            history.next.clear();
        }
    }

    pub fn navigate(&mut self, forward: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.storage.open() {
            return;
        }
        if self.drawer {
            self.drawer = false;
            cx.notify();
            return;
        }
        if self.phase != crate::setup::Phase::Library
            || self.capturing_shortcut()
            || self.audio_sources_open()
            || self.erase.open()
            || self.confirm.is_some()
            || self.date.is_some()
            || self.calendar.has_editor()
            || self.tasks.has_editor()
            || self.objects.has_editor()
            || self.schedule.open()
            || self.vocabulary.edit.is_some()
            || !matches!(self.help, crate::help::Help::Closed)
            || !self.commit_inline(cx)
            || !self.flush_note(cx)
        {
            return;
        }
        self.observe_navigation(cx);
        let pages = self.visible_pages();
        let active = self.location();
        let (from, to) = if forward {
            (&mut self.history.next, &mut self.history.previous)
        } else {
            (&mut self.history.previous, &mut self.history.next)
        };
        let mut target = None;
        while let Some(visit) = from.pop() {
            if visit
                .current
                .as_ref()
                .is_some_and(|id| self.profile.library.get(id).is_none())
                || (!matches!(visit.page, Page::Settings | Page::Search)
                    && !pages.contains(&visit.page))
            {
                continue;
            }
            if !visit.same_location(&active) {
                to.push(active);
                target = Some(visit);
                break;
            }
        }
        if let Some(visit) = target {
            self.page = visit.page;
            self.tab = visit.detail;
            self.filter = visit.filter;
            self.current = visit.current.clone();
            if visit.page == Page::Settings {
                self.open_settings(visit.settings, cx);
            } else if visit.page == Page::Search {
                self.find
                    .restore_results(visit.query.clone(), visit.results_top);
                self.search
                    .update(cx, |field, cx| field.set_value(visit.query.clone(), cx));
            }
            self.editing = None;
            if let Some(destination) = visit.search_destination {
                let at = match destination {
                    SearchDestination::Entry => None,
                    SearchDestination::Timestamp(at) => Some(at),
                };
                self.reveal_search_destination(at, cx);
            }
            self.history.present = Some(visit);
        } else if !forward && self.current.is_some() {
            self.current = None;
            self.history.present = Some(self.location());
        } else {
            return;
        }
        self.editing = None;
        self.search_open = false;
        self.focus.focus(win, cx);
        cx.notify();
    }
}

fn browser_direction(key: &Keystroke, mac: bool) -> Option<NavigationDirection> {
    let mods = key.modifiers;
    if mods.shift || mods.control || mods.function {
        return None;
    }
    match (key.key.as_str(), mods.platform, mods.alt) {
        ("back", false, false) => Some(NavigationDirection::Back),
        ("forward", false, false) => Some(NavigationDirection::Forward),
        // Option + arrow moves the caret by words on macOS.
        ("left", false, true) if !mac => Some(NavigationDirection::Back),
        ("right", false, true) if !mac => Some(NavigationDirection::Forward),
        ("[" | "х" | "Х", true, false) if mac => Some(NavigationDirection::Back),
        ("]" | "ъ" | "Ъ", true, false) if mac => Some(NavigationDirection::Forward),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Keystroke, NavigationDirection, browser_direction};

    #[test]
    fn browser_shortcuts_follow_the_platform_and_cyrillic_layout() {
        for (mac, shortcut, expected) in [
            (true, "cmd-[", Some(NavigationDirection::Back)),
            (true, "cmd-х", Some(NavigationDirection::Back)),
            (true, "cmd-ъ", Some(NavigationDirection::Forward)),
            (true, "alt-left", None),
            (true, "cmd-shift-ъ", None),
            (false, "alt-left", Some(NavigationDirection::Back)),
            (false, "alt-right", Some(NavigationDirection::Forward)),
            (false, "back", Some(NavigationDirection::Back)),
            (false, "forward", Some(NavigationDirection::Forward)),
            (false, "ctrl-alt-right", None),
        ] {
            let key = Keystroke::parse(shortcut).unwrap();
            assert_eq!(browser_direction(&key, mac), expected, "{shortcut}");
        }
    }
}
