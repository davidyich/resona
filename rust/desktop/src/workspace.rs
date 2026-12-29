use crate::{
    Resona,
    detail::Tab,
    profile::VERSION,
    scrollbar::MainScroll,
    style::{Language, drag, icon},
};
use gpui::{prelude::*, *};

pub const TOOLBAR_OVERLAP: f32 = 20.;
const TOOLBAR_HEIGHT: f32 = 52.;
pub(crate) const STATUS_HEIGHT: f32 = 30.;
const FOOTER_BOTTOM: Pixels = px(4.);
const TAB_OVERLAP: f32 = 32.;
const SIDEBAR_WIDTH: f32 = 216.;
const SIDEBAR_MARGIN: f32 = 4.;
const ISLAND_INSET: f32 = 6.;
pub(crate) const PANEL_EDGE: f32 = 8.;
pub(crate) const RECORDER_INSET: Pixels = px(PANEL_EDGE - ISLAND_INSET);
const HEADER_CONTROL: Pixels = px(TOOLBAR_HEIGHT - 2. * (SIDEBAR_MARGIN + PANEL_EDGE));
pub(crate) const SIDEBAR_CONTROL_RADIUS: f32 = 11.;

/// A flex column gives spare space to the two auto margins. When the
/// viewport is too short, the group can scroll from its first line.
pub(crate) fn empty_state() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .min_w_0()
        .mt_auto()
        .mb_auto()
        .py(px(12.))
        .gap(px(10.))
        .text_center()
}

pub enum PanelRestore {
    CloseDrawer,
    Collapse,
    Unchanged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Search,
    Dictations,
    Calendar,
    Tasks,
    Objects,
    Dictionary,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Meeting,
    Note,
    Summary,
}

impl Page {
    fn info(self, l: Language) -> (&'static str, &'static str, &'static [u8]) {
        match self {
            Self::Search => (
                "search-results",
                l.t("Результаты поиска", "Search results"),
                include_bytes!("../art/Search.svg"),
            ),
            Self::Library => (
                "all",
                l.t("Все записи", "All recordings"),
                include_bytes!("../art/LibraryBig.svg"),
            ),
            Self::Dictations => (
                "showDictations",
                l.t("Диктовки", "Dictations"),
                include_bytes!("../art/AudioLines.svg"),
            ),
            Self::Calendar => (
                "showCalendar",
                l.t("Календарь", "Calendar"),
                include_bytes!("../art/CalendarDays.svg"),
            ),
            Self::Tasks => (
                "showTasks",
                l.t("Задачи", "Tasks"),
                include_bytes!("../art/ListTodo.svg"),
            ),
            Self::Objects => (
                "showObjects",
                l.t("Объекты", "Objects"),
                include_bytes!("../art/Orbit.svg"),
            ),
            Self::Dictionary => (
                "showVocabulary",
                l.t("Словарь", "Dictionary"),
                include_bytes!("../art/BookA.svg"),
            ),
            Self::Settings => (
                "settings",
                l.t("Настройки", "Settings"),
                include_bytes!("../art/Settings.svg"),
            ),
        }
    }
}

impl Resona {
    fn nav(&self, page: Page, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let (id, label, image) = page.info(self.lang);
        p.control(id, label)
            .aria_toggled((self.page == page).into())
            .justify_start()
            .px(px(12.))
            .h(px(if self.profile.size.height <= px(490.) {
                32.
            } else {
                36.
            }))
            .flex_none()
            .gap(px(12.))
            .rounded(px(SIDEBAR_CONTROL_RADIUS))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .when(self.page == page, |el| {
                el.bg(p
                    .ink
                    .opacity(if p.glass && p.ink.l > 0.5 { 0.13 } else { 0.08 }))
            })
            .hover(|s| s.bg(p.menu_hover()))
            .focus_visible(|s| s.bg(p.menu_hover()).text_color(p.ink))
            .child(icon(image, 17.).text_color(if self.page == page { p.ink } else { p.muted }))
            .child(label)
            .when(page == Page::Objects, |el| {
                el.child(self.beta_badge("nav-beta"))
            })
            .on_click(cx.listener(move |app, _, win, cx| {
                if app.drawer {
                    app.focus.focus(win, cx);
                }
                if page == Page::Settings {
                    app.open_settings(crate::settings::Tab::System, cx);
                    return;
                }
                app.navigate_to_list(page, Filter::All, cx);
            }))
    }

    pub(crate) fn navigate_to_list(
        &mut self,
        page: Page,
        filter: Filter,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return false;
        }
        self.appearance.reset();
        self.page = page;
        self.provider = None;
        self.current = None;
        self.editing = None;
        self.drawer = false;
        self.filter = filter;
        self.search_open = false;
        cx.notify();
        true
    }

    fn set_sidebar(&mut self, shown: bool, narrow: bool, win: &mut Window, cx: &mut Context<Self>) {
        // A manual change supersedes the automatic restore after recording.
        if self.recording_panel.is_some() {
            self.recording_panel = Some(PanelRestore::Unchanged);
        }
        self.focus.focus(win, cx);
        if narrow {
            self.drawer = shown;
        } else {
            self.collapsed = !shown;
        }
        cx.notify();
    }

    fn sidebar(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let prefs = self.profile.library.settings();
        let pages = self.visible_pages();
        let newer = self.updates.newer_version();
        let short = self.profile.size.height <= px(490.);
        let collapse = p
            .icon_button("collapse", l.t("Скрыть панель", "Hide sidebar"))
            .w(px(32.))
            .h(HEADER_CONTROL)
            .child(icon(include_bytes!("../art/Sidebar.svg"), 16.).text_color(p.muted))
            .on_click(cx.listener(move |app, _, win, cx| app.set_sidebar(false, narrow, win, cx)));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(TOOLBAR_HEIGHT))
            .mt(px(-SIDEBAR_MARGIN - ISLAND_INSET))
            .pr(px(PANEL_EDGE - ISLAND_INSET))
            .flex_none()
            .child(div().pl(px(5.)).when(cfg!(windows), |el| {
                el.child(crate::style::move_area(p.mark(false)))
            }))
            .child(
                self.appearance.observe(
                    "sidebar-header",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .when(!narrow || newer.is_some(), |row| {
                            let hint = match newer {
                                Some(version) => format!(
                                    "{} {version}",
                                    l.t("Посмотреть обновление Resona", "View Resona update")
                                ),
                                None => l.t("Проверить обновления", "Check for updates").to_owned(),
                            };
                            row.child(
                                p.control("sidebar-version", hint.clone())
                                    .track_focus(&self.support.version)
                                    .tooltip(crate::appearance::hint(hint, p))
                                    .flex_none()
                                    .h(HEADER_CONTROL)
                                    .px(px(6.))
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .font_features(crate::style::tabular_numbers())
                                    .font_weight(FontWeight::MEDIUM)
                                    .rounded(HEADER_CONTROL / 2.)
                                    .bg(p.secondary)
                                    .text_color(p.muted)
                                    .when(newer.is_some(), |s| {
                                        s.bg(p.accent.opacity(0.12)).text_color(p.accent)
                                    })
                                    .hover(|s| s.bg(p.secondary_hover()).text_color(p.ink))
                                    .on_click(
                                        cx.listener(|app, _, win, cx| app.open_updates(win, cx)),
                                    )
                                    .child(if newer.is_some() {
                                        l.t("Обновить", "Update").to_owned()
                                    } else {
                                        VERSION.replace("-beta.", " β")
                                    }),
                            )
                        })
                        .child(collapse),
                ),
            );
        let island = || {
            div()
                .flex()
                .flex_col()
                .p(px(ISLAND_INSET))
                .rounded(px(SIDEBAR_CONTROL_RADIUS + ISLAND_INSET))
                .bg(p.ink.opacity(if p.ink.l > 0.5 { 0.06 } else { 0.04 }))
                .shadow(vec![p.hairline()])
        };
        let sections = self
            .appearance
            .observe("sidebar-pages", div())
            .id("sidebar-navigation")
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(if short { 2. } else { 3. }))
            .children(pages.into_iter().map(|page| self.nav(page, cx)));
        let nav = island()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(crate::scrollbar::vertical(
                "sidebar-scroll",
                div().relative().flex_1().min_h_0(),
                sections,
                p.ink,
            ))
            .child(
                self.nav(Page::Settings, cx)
                    .mt(px(if short { 8. } else { 14. })),
            );
        let nav = self.appearance.observe("sidebar-nav", nav);
        let recorder = island().flex_none().child(self.recorder_panel(cx));
        div()
            .flex()
            .flex_col()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .p(px(SIDEBAR_MARGIN))
            .gap(px(SIDEBAR_MARGIN))
            // The drawer can cover titles, so keep its backing opaque.
            .when(narrow, |el| el.bg(p.bg))
            .child(nav)
            .when(
                prefs["meetingsEnabled"] != false || prefs["voiceNotesEnabled"] != false,
                |el| el.child(recorder),
            )
    }

    // A manually collapsed recorder stays collapsed until the user asks for it.
    fn hidden_meeting_reminder(&self, narrow: bool, cx: &Context<Self>) -> Option<Div> {
        let (id, minutes) = self.quiet_prompt()?;
        if (if narrow { self.drawer } else { !self.collapsed }) || self.notification.is_some() {
            return None;
        }
        let id = id.to_owned();
        let p = self.palette;
        let label = match self.lang {
            Language::Ru => format!("Нет речи {minutes} мин · Показать запись"),
            Language::En => format!("No speech for {minutes} min · Show recorder"),
            Language::Es => format!("{minutes} min sin voz · Mostrar grabadora"),
            Language::Pt => format!("{minutes} min sem fala · Mostrar gravador"),
            Language::Zh => format!("{minutes} 分钟未检测到语音 · 显示录音面板"),
        };
        let button = p
            .button("show-quiet-meeting", label.clone())
            .occlude()
            .rounded(px(15.))
            .px(px(14.))
            .h(px(42.))
            .text_color(p.ink)
            .child(label)
            .on_click(cx.listener(move |app, _, win, cx| {
                if app.quiet_prompt().is_some_and(|(current, _)| current == id) {
                    app.set_sidebar(true, narrow, win, cx);
                    app.focus_quiet_action(win, cx);
                }
            }));
        let button = div()
            .rounded(px(15.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .child(button);
        Some(
            div()
                .absolute()
                .top(px(58.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(crate::motion::enter_anchored("quiet-in", button, -6.)),
        )
    }

    fn toolbar(&self, opener: f32, narrow: bool, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let title = if self.current.is_some() && self.page == Page::Library {
            self.recording_back_label()
                .unwrap_or_else(|| self.page.info(l).1)
        } else {
            self.page.info(l).1
        };
        let prefs = self.profile.library.settings();
        let can_record = prefs["meetingsEnabled"] != false
            || prefs["voiceNotesEnabled"] != false
            || self.recording_state().is_some();
        let chrome = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(TOOLBAR_HEIGHT))
            .flex_none()
            // With the sidebar open, the traffic lights are already in its header.
            .pl(px(if cfg!(windows) {
                24.
            } else {
                24. + 62. * opener
            }))
            .pr(if cfg!(any(windows, target_os = "macos")) {
                (px(TOOLBAR_HEIGHT) - crate::style::WINDOW_CONTROL) / 2.
            } else {
                px(if narrow { 10. } else { 18. })
            })
            .when(opener > 0., |el| {
                el.child(
                    p.icon_button("expand", l.t("Показать панель", "Show sidebar"))
                        .h(px(32.))
                        .w(px(32.) * opener)
                        .mr(px(-6.) * (1. - opener))
                        .opacity(opener)
                        .overflow_hidden()
                        .child(icon(include_bytes!("../art/Sidebar.svg"), 16.).text_color(p.muted))
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.set_sidebar(true, narrow, win, cx)
                        })),
                )
            });
        let chrome = if self.current.is_some() {
            chrome.child(
                p.button("back", title)
                    .px(px(10.))
                    .h(px(32.))
                    .text_color(p.muted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(include_bytes!("../art/ArrowLeft.svg"), 16.).text_color(p.muted))
                    .child(title)
                    .on_click(cx.listener(|app, _, win, cx| app.navigate(false, win, cx))),
            )
        } else {
            chrome.child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(crate::style::move_area)
                    .child(title),
            )
        };
        chrome
            .when(self.page == Page::Objects && self.current.is_none(), |el| {
                el.child(self.beta_badge("title-beta").ml(px(2.)))
            })
            .when(self.page == Page::Tasks && self.current.is_none(), |row| {
                row.child(self.task_space_tabs(cx))
            })
            .when(
                self.page == Page::Dictations && self.current.is_none(),
                |row| row.child(self.dictation_button(cx).ml(px(6.)).flex_none()),
            )
            .child(drag())
            .when(can_record, |row| {
                row.child(
                    p.icon_button("mini", l.t("Свернуть в панель", "Collapse to bar"))
                        .size(crate::style::WINDOW_CONTROL)
                        .child(
                            icon(include_bytes!("../art/Minimize2.svg"), 16.).text_color(p.muted),
                        )
                        .on_click(cx.listener(|app, _, win, cx| app.open_mini(true, win, cx))),
                )
            })
            .when(cfg!(windows), |el| {
                el.child(
                    self.appearance
                        .observe("window-buttons", p.frame(l, self.close_to_tray(), cx)),
                )
            })
    }

    pub fn main_width(&self) -> Pixels {
        let width = self.profile.size.width;
        if width <= px(780.) {
            width
        } else {
            width - px(SIDEBAR_WIDTH) * self.motion.docked_fraction(self.collapsed)
        }
    }

    pub(crate) fn dock_visible(&self) -> bool {
        self.page != Page::Settings && self.profile.library.has_searchable_entries()
    }

    pub(crate) fn dock_end_inset(&self) -> Pixels {
        if self.dock_visible() {
            px(crate::dock::END)
        } else {
            px(0.)
        }
    }

    pub(crate) fn status_footer(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let main_width = self.main_width();
        let compact_status = main_width < px(700.);
        let footer = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_end()
            .h(px(STATUS_HEIGHT))
            .pt(px(2.))
            .pb(FOOTER_BOTTOM)
            .pl(px(if compact_status { 10. } else { 20. }))
            .pr(if cfg!(windows) {
                FOOTER_BOTTOM
            } else {
                px(if compact_status { 10. } else { 12. })
            })
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(18.))
            .font_features(crate::style::tabular_numbers())
            .text_color(p.muted)
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .children(self.import_summary(cx))
                    .children(self.processing_status(main_width, cx)),
            )
            .child(self.archive_status(cx))
            .child(self.help_button(cx));
        self.appearance.observe("status-footer", footer)
    }

    pub fn workspace(&mut self, size: Size<Pixels>, win: &mut Window, cx: &Context<Self>) -> Div {
        let narrow = size.width <= px(780.);
        // Reveal the recorder once per session. A later manual close must
        // survive duration ticks and pause/resume.
        if self.recording_state().is_some() {
            if self.recording_panel.is_none() {
                self.recording_panel = Some(if narrow && !self.drawer {
                    self.drawer = true;
                    PanelRestore::CloseDrawer
                } else if !narrow && self.collapsed {
                    self.collapsed = false;
                    PanelRestore::Collapse
                } else {
                    PanelRestore::Unchanged
                });
            }
        } else {
            match self.recording_panel.take() {
                Some(PanelRestore::CloseDrawer) => self.drawer = false,
                Some(PanelRestore::Collapse) => self.collapsed = true,
                _ => {}
            }
        }
        if !narrow {
            self.drawer = false;
        }
        let fraction = self.motion.sidebar_frame(
            narrow,
            if narrow { self.drawer } else { !self.collapsed },
            win,
        );
        let opener = if narrow { 1. } else { 1. - fraction };
        let main_width = self.main_width();
        if self.current.is_none() {
            self.reader = crate::detail::Reader::default();
        } else if self.page == Page::Library {
            self.prepare_catalog();
        }
        let graph = self.graph_active();
        let (body, scroll) = if let Some(entry) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        {
            let scroll = if self.tab == Tab::Transcript && entry.kind != "dictation" {
                self.reader.prepare(entry, self.profile.library.revision());
                MainScroll::Virtual(self.reader.list.clone())
            } else {
                MainScroll::Document((self.tab == Tab::Tasks).then(|| self.review_scroll().clone()))
            };
            (self.detail(entry, cx), scroll)
        } else if self.page == Page::Settings {
            let scroll =
                (self.settings_tab == crate::settings::Tab::Voice).then(|| self.voice_scroll());
            (self.settings(cx), MainScroll::Document(scroll))
        } else if self.page == Page::Dictionary {
            (self.words(cx), MainScroll::Document(None))
        } else if self.page == Page::Calendar {
            (
                self.calendar_at(main_width, cx),
                MainScroll::Embedded(self.calendar_scroll().clone()),
            )
        } else if self.page == Page::Tasks {
            (
                self.tasks(cx),
                MainScroll::Embedded(self.tasks_scroll().clone()),
            )
        } else if self.page == Page::Objects {
            let scroll = if graph {
                MainScroll::None
            } else {
                MainScroll::Document(None)
            };
            (
                self.objects_page(main_width, size.height - px(82.), cx),
                scroll,
            )
        } else if self.page == Page::Search {
            (
                self.search_results(cx),
                MainScroll::Virtual(self.search_scroll()),
            )
        } else {
            self.recordings(main_width, cx)
        };
        let virtualized = matches!(&scroll, MainScroll::Virtual(_));
        let embedded = matches!(&scroll, MainScroll::Embedded(_));
        let dock = self.dock_visible();
        // The calendar and the graph own their edges. All other pages
        // under the floating input share its measured progressive mask.
        let fade = dock && !graph && (self.current.is_some() || self.page != Page::Calendar);
        let settings = self.page == Page::Settings && self.current.is_none();
        let saving = settings && self.settings_changed(cx);
        let save_overlap = if saving {
            px(crate::settings::SAVE_OVERLAP)
        } else {
            px(0.)
        };
        let overlap = if graph {
            TOOLBAR_HEIGHT
        } else if settings {
            TAB_OVERLAP
        } else if virtualized || self.current.is_some() {
            TOOLBAR_OVERLAP
        } else {
            0.
        };
        let inset = if graph {
            px(0.)
        } else if fade && (self.current.is_some() || self.page != Page::Tasks) {
            self.dock_clearance - px(crate::dock::END)
        } else if fade {
            // Task lists have a separate scroller and reserve their own 88px.
            px(0.)
        } else {
            px(STATUS_HEIGHT) + save_overlap
        };
        let scroll_id = if let Some(id) = self.current.as_deref() {
            format!("entry-{id}-{}", self.tab as usize)
        } else if self.page == Page::Settings {
            format!("settings-{}", self.settings_tab as usize)
        } else if self.page == Page::Library {
            // The list resets its own position on a filter change. Preserve
            // the identity of the filter strip across that reset.
            "library".to_owned()
        } else if self.page == Page::Objects {
            // Graph and timeline must retain the same saved scroll handle.
            if dock { "dock-page-objects" } else { "objects" }.to_owned()
        } else if fade && !virtualized {
            format!("dock-page-{}-{}", self.page as usize, self.filter as usize)
        } else {
            format!("page-{}-{}", self.page as usize, self.filter as usize)
        };
        let handle = self.main_scroll(&scroll_id, scroll);
        let track_top = px(TOOLBAR_HEIGHT)
            + if settings {
                px(crate::settings::TABS_HEIGHT)
            } else {
                px(0.)
            };
        let scrollbar =
            self.scrollbar
                .main_layer(self.palette.ink, track_top, px(STATUS_HEIGHT), embedded);
        let body = if virtualized || overlap == 0. {
            body
        } else {
            div()
                .pt(px(overlap))
                .when(settings, |el| {
                    let margin = crate::settings::inset(main_width);
                    el.pl(margin - px(12.))
                        .pr(margin - px(22.).min(main_width * 0.038))
                })
                .child(body)
        };
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .pt(px(TOOLBAR_HEIGHT))
            .children(self.objects_grid())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .when(settings, |el| el.pt(px(crate::settings::TABS_HEIGHT)))
                    .child(
                        div()
                            .id(SharedString::from(scroll_id))
                            .when(!embedded, |el| el.overflow_hidden())
                            .when_some(handle, |el, handle| {
                                el.overflow_y_scroll()
                                    .restrict_scroll_to_axis()
                                    .track_scroll(&handle)
                            })
                            .flex_1()
                            .min_h_0()
                            .when(!graph, |el| {
                                // Keep the 0.2.5 dip in contrast during the 245 ms
                                // resize, without a sudden change on reversal.
                                let dip = if narrow {
                                    0.
                                } else {
                                    0.22 * 4. * fraction * (1. - fraction)
                                };
                                el.opacity(self.motion.opacity * (1. - dip))
                            })
                            .mt(px(-overlap))
                            .mb(inset)
                            .when(settings, |el| el.pb(save_overlap))
                            .child(body),
                    )
                    .when(settings, |el| {
                        el.child(
                            self.settings_tabs(main_width, cx)
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .occlude(),
                        )
                    }),
            )
            .when(fade, |el| el.child(self.dock_edge()))
            .when(
                !self.storage.open()
                    && !self.archive_guide_open()
                    && self.help == crate::help::Help::Closed
                    && !self.objects.has_editor()
                    && !self.tasks.has_editor()
                    && !self.schedule.open()
                    && !self.erase.open(),
                |el| el.child(scrollbar),
            )
            .when(saving, |el| el.child(self.settings_actions(main_width, cx)))
            .child(
                self.toolbar(opener, narrow, cx)
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .occlude(),
            )
            .child(self.status_footer(cx))
            .when(dock, |el| el.child(self.dock(main_width, cx)))
            .children(self.hidden_meeting_reminder(narrow, cx));
        let root = div()
            .flex()
            .size_full()
            .when(!narrow && fraction > 0., |root| {
                // Keep the rail at its natural width while the viewport slides.
                // The recorder, icons and labels never squeeze or rewrap.
                root.child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(SIDEBAR_WIDTH) * fraction)
                        .h_full()
                        .overflow_hidden()
                        .child(self.sidebar(false, cx).absolute().top_0().right_0()),
                )
            })
            .child(main)
            .when(narrow && (self.drawer || fraction > 0.), |root| {
                // The 0.2.5 shade filters the page even with solid surfaces.
                // The drawer itself stays opaque and never samples the desktop.
                let tint = Hsla::from(rgb(0x111111)).opacity(2. / 15.);
                let shade = if cfg!(feature = "dock-filter")
                    && !resona_platform::preferences::current().reduce_transparency
                {
                    crate::style::backdrop(8., tint)
                } else {
                    tint.into()
                };
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .opacity(fraction)
                        .bg(shade)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|app, _, _, cx| {
                                app.drawer = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            self.sidebar(true, cx)
                                .top(px(5. * (1. - fraction)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                        ),
                )
            });
        self.import_target(root, cx)
    }
}
