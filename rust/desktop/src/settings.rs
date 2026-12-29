use crate::{Page, Resona, provider::ProviderForm, style::Language};
use gpui::{prelude::*, *};

// Mirrors .content and .settings. Each side reserves a scrollbar gutter.
pub fn inset(width: Pixels) -> Pixels {
    ((width - px(720.)) * 0.5).max(px(10.) + (width * 0.038).clamp(px(16.), px(42.)))
}

pub const TABS_HEIGHT: f32 = 12. + ACTION_HEIGHT + 7. + 16.;
pub const ACTION_HEIGHT: f32 = 34.;
pub(crate) const SWITCH_HEIGHT: f32 = 24.;
pub const ACTION_PADDING: f32 = 12.;
pub const SAVE_OVERLAP: f32 = ACTION_PADDING + ACTION_HEIGHT / 2.;
pub(crate) const GROUP_GAP: f32 = 12.;

pub(crate) fn settings_stack() -> Div {
    div().flex().flex_none().flex_col().min_w_0().gap(px(20.))
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    System,
    Appearance,
    Features,
    Voice,
    Analysis,
    Data,
    #[cfg(feature = "test-channel")]
    Testing,
}
impl Tab {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::System => l.t("Система", "System"),
            Self::Appearance => l.t("Оформление", "Appearance"),
            Self::Features => l.t("Функции", "Features"),
            Self::Voice => l.t("Голос", "Voice"),
            Self::Analysis => l.t("Анализ", "Analysis"),
            Self::Data => l.t("Данные", "Data"),
            #[cfg(feature = "test-channel")]
            Self::Testing => l.t("Тестирование", "Testing"),
        }
    }
}

impl Resona {
    pub(crate) fn settings_heading(
        &self,
        title: &'static str,
        description: Option<&'static str>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(4.))
            .px(px(2.))
            .child(
                div()
                    .id(title)
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(description, |d, text| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(self.palette.muted)
                        .child(text),
                )
            })
    }

    pub(crate) fn settings_section(
        &self,
        title: &'static str,
        description: Option<&'static str>,
    ) -> Div {
        div()
            .flex()
            .flex_none()
            .flex_col()
            .min_w_0()
            .gap(px(GROUP_GAP))
            .child(self.settings_heading(title, description))
    }

    pub(crate) fn setting_field<T: Styled>(&self, control: T) -> T {
        self.palette.setting_surface(control)
    }

    pub fn open_settings(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        self.refresh_models();
        if self.provider.is_none() {
            self.provider = Some(ProviderForm::from_settings(
                self.profile.library.settings(),
                None,
                self.lang,
                cx,
            ));
        }
        self.current = None;
        self.editing = None;
        self.page = Page::Settings;
        self.drawer = false;
        self.enter_tab(tab, cx);
        self.search_open = false;
        cx.notify();
    }

    fn enter_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == Tab::Voice && self.models.missing_dictation_model {
            self.voice_scroll().set_offset(point(px(0.), px(0.)));
        }
        #[cfg(feature = "test-channel")]
        if tab == Tab::Testing && self.settings_tab != tab {
            self.test_tools.select_current(&self.profile);
        }
        self.settings_tab = tab;
        self.enter_access_settings(cx);
    }

    pub fn settings_tabs(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let narrow = width < px(675.);
        let p = self.palette;
        let l = self.lang;
        let tabs = [
            Tab::System,
            Tab::Appearance,
            Tab::Features,
            Tab::Voice,
            Tab::Analysis,
            Tab::Data,
            #[cfg(feature = "test-channel")]
            Tab::Testing,
        ];
        div()
            .flex_none()
            .px(inset(width) - px(8.))
            .pt(px(12.))
            .pb(px(7.))
            .child(
                div()
                    .flex()
                    .px(px(8.))
                    .gap(px(if narrow { 1. } else { 3. }))
                    .items_center()
                    .font_weight(FontWeight::MEDIUM)
                    .children(tabs.into_iter().map(|tab| {
                        let title = tab.label(l);
                        let current = self.settings_tab == tab;
                        p.tab(("settings-tab", tab as usize), title, current)
                            .when(
                                tab == Tab::Voice && self.models.missing_dictation_model,
                                |item| {
                                    item.gap(px(5.)).child(
                                        div()
                                            .id("voice-model-needed")
                                            .flex_none()
                                            .size(px(6.))
                                            .rounded_full()
                                            .bg(p.accent),
                                    )
                                },
                            )
                            .flex_none()
                            .whitespace_nowrap()
                            .h(px(ACTION_HEIGHT))
                            .px(px(if narrow { 6. } else { 9. }))
                            .when(narrow, |item| item.text_size(px(12.)).line_height(px(18.)))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.escape_appearance(cx);
                                app.enter_tab(tab, cx);
                                app.focus.focus(win, cx);
                                cx.notify();
                            }))
                    }))
                    .map(|row| self.appearance.observe("settings-tabs", row))
                    .id("settings-tabs")
                    .overflow_x_scroll(),
            )
    }

    pub fn settings(&self, cx: &Context<Self>) -> Div {
        let body = settings_stack()
            .pl(px(12.))
            .pr(px(22.))
            .pt(px(6.))
            .pb(px(20.));
        let body = match self.settings_tab {
            Tab::System => body
                .child(self.access_settings(cx))
                .when(!self.shortcuts_reserved(), |d| {
                    d.child(self.dictation_settings(cx))
                })
                .child(self.startup_settings(cx)),
            Tab::Appearance => body.child(self.appearance_settings(cx)),
            Tab::Features => body.child(self.section_settings(cx)),
            Tab::Voice => body.child(self.voice(cx)),
            Tab::Analysis => body.when_some(self.provider.as_ref(), |el, form| {
                el.child(self.provider_settings(form, cx))
            }),
            Tab::Data => body
                .child(self.storage_settings(cx))
                .child(self.archive_settings(cx))
                .child(self.erase_settings(cx)),
            #[cfg(feature = "test-channel")]
            Tab::Testing => body.child(self.testing(cx)),
        };
        self.appearance.observe("settings-content", body)
    }

    fn discard_settings(&mut self, cx: &mut Context<Self>) {
        self.provider = Some(ProviderForm::from_settings(
            self.profile.library.settings(),
            None,
            self.lang,
            cx,
        ));
        self.appearance.reset();
        self.discard_voice_changes(cx);
        cx.notify();
    }

    pub(crate) fn settings_actions(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let cancel = self.lang.t("Отменить", "Cancel");
        let save = self.lang.t("Сохранить", "Save");
        let control = |id, label: &'static str| {
            p.control(id, label)
                .h(px(ACTION_HEIGHT))
                .font_weight(FontWeight::MEDIUM)
                .occlude()
                .child(label)
        };
        let actions = div()
            .absolute()
            .right(inset(width))
            .bottom(px(30. + ACTION_PADDING))
            .flex()
            .gap(px(8.))
            .items_center()
            .child(
                p.secondary_action(control("settings-cancel", cancel), true)
                    .px(px(10.))
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.discard_settings(cx);
                        app.focus.focus(win, cx);
                    })),
            )
            .child(
                p.primary(control("settings-save", save), true)
                    .px(px(14.))
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.save_provider(cx);
                        app.focus.focus(win, cx);
                    })),
            );
        self.appearance.observe("settings-actions", actions)
    }
}
