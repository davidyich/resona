use crate::{
    Resona,
    appearance::Picker,
    style::{Language, drag, icon},
};
use gpui::{prelude::*, *};
use serde_json::json;

mod access;
mod audio;
mod controls;
mod flow;
mod models;
#[cfg(all(
    test,
    any(
        windows,
        all(target_os = "macos", feature = "test-channel", feature = "gpu-probe")
    )
))]
pub(crate) mod render_test;
#[cfg(test)]
mod tests;
use controls::{Menu, picker_anchor};
pub use flow::{Goal, Guide, Phase};
use flow::{Signal, Step};
use models::Plan;
use resona_audio::{Kind, speech::ModelId};

impl Resona {
    pub(crate) fn pick_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        if self.phase == Phase::Guide(Goal::Access) {
            self.lang = lang;
            self.remember_guide();
        } else if self.phase == Phase::Welcome {
            self.lang = lang;
        } else if let Err(e) = self.set_ui_language(lang) {
            self.error = Some(e.to_string());
        }
        cx.notify();
    }

    pub fn setup(&self, size: Size<Pixels>, cx: &Context<Self>) -> Div {
        let body = match self.phase {
            Phase::Welcome => self.welcome(size, cx),
            Phase::Guide(goal) => self.guide(goal, size, cx),
            Phase::Models => self.model_setup(size, cx),
            Phase::Library => unreachable!("Library has a separate workspace"),
        };
        self.setup_frame(size, body, cx)
    }
}

impl WelcomeHost for Resona {
    fn offer_import(&self) -> bool {
        self.storage.welcome_import
    }
    fn select_import(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.languages = false;
        self.begin_library_import(cx);
    }
    fn setup_palette(&self) -> crate::style::Palette {
        self.palette
    }
    fn setup_buttons(&self, cx: &Context<Self>) -> Div {
        self.palette.frame(self.lang, false, cx)
    }
    fn select_goal(&mut self, goal: Option<Goal>, win: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(win, cx);
        self.begin(goal, cx);
    }
    #[cfg(feature = "test-channel")]
    fn select_library(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.switch_workspace(true, win, cx);
    }
}

pub(crate) trait WelcomeHost: crate::appearance::PickerHost {
    fn offer_import(&self) -> bool;
    fn select_import(&mut self, win: &mut Window, cx: &mut Context<Self>);
    fn setup_palette(&self) -> crate::style::Palette;
    fn setup_buttons(&self, cx: &Context<Self>) -> Div;
    fn select_goal(&mut self, goal: Option<Goal>, win: &mut Window, cx: &mut Context<Self>);
    #[cfg(feature = "test-channel")]
    fn select_library(&mut self, win: &mut Window, cx: &mut Context<Self>);

    fn choice(&self, goal: Goal, compact: bool, cx: &Context<Self>) -> Stateful<Div> {
        let l = self.picker_language();
        let (id, art, label, description) = match goal {
            Goal::Dictation => (
                "dictation",
                include_bytes!("../art/Dictate.svg").as_slice(),
                l.t("Только диктовка", "Dictation only"),
                l.t(
                    "Вводите текст голосом в любом приложении.",
                    "Speak to type in any app.",
                ),
            ),
            _ => (
                "combined",
                include_bytes!("../art/Combined.svg").as_slice(),
                l.t("Диктовка и встречи", "Dictation and meetings"),
                l.t(
                    "Записывайте встречи и получайте расшифровки.",
                    "Dictate text and record conversations.",
                ),
            ),
        };
        let p = self.setup_palette();
        let height = if compact { 80. } else { 120. };
        p.control(id, label)
            .aria_description(description)
            .flex_1()
            .min_w_0()
            .flex_col()
            .items_start()
            .justify_start()
            .min_h(px(if compact { 202. } else { 260. }))
            .p(px(if compact { 16. } else { 20. }))
            .gap(px(if compact { 6. } else { 10. }))
            .rounded(px(16.))
            .bg(p.ink.opacity(0.05))
            .hover(|s| s.bg(p.ink.opacity(0.09)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .mb(px(if compact { 2. } else { 8. }))
                    .child(
                        svg()
                            .data(art)
                            .w(px(height * 4. / 3.))
                            .h(px(height))
                            .text_color(p.accent),
                    ),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .child(
                div()
                    .w_full()
                    .line_height(px(19.5))
                    .text_color(p.muted)
                    .child(description),
            )
            .on_click(cx.listener(move |app, _, win, cx| {
                app.select_goal(Some(goal), win, cx);
            }))
    }

    fn welcome(&self, size: Size<Pixels>, cx: &Context<Self>) -> Div {
        let compact = size.height <= px(530.);
        let l = self.picker_language();
        let p = self.setup_palette();
        let skip = l.t("Пропустить", "Skip");
        let links = div()
            .flex()
            .w_full()
            .mt(px(16.))
            .justify_between()
            .text_color(p.muted)
            .child(
                p.button("skip", skip)
                    .h(px(34.))
                    .px(px(8.))
                    .child(skip)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.select_goal(None, win, cx);
                    })),
            );
        let links = links.when(self.offer_import(), |links| {
            let import = l.t("Импорт из Resona 0.2.5", "Import from Resona 0.2.5");
            links.child(
                p.button("welcome-import", import)
                    .h(px(34.))
                    .px(px(8.))
                    .text_color(p.accent)
                    .child(icon(include_bytes!("../art/FolderOpen.svg"), 16.))
                    .child(import)
                    .on_click(cx.listener(|app, _, win, cx| app.select_import(win, cx))),
            )
        });
        #[cfg(feature = "test-channel")]
        let links = links.when(!self.offer_import(), |links| {
            let open = l.t("Открыть библиотеку", "Open library");
            links.child(
                p.button("open-library", open)
                    .h(px(34.))
                    .px(px(8.))
                    .child(icon(include_bytes!("../art/LibraryBig.svg"), 16.).text_color(p.muted))
                    .child(open)
                    .on_click(cx.listener(|app, _, win, cx| app.select_library(win, cx))),
            )
        });
        div()
            .flex()
            .flex_col()
            .items_center()
            .w((size.width - px(52.)).min(px(568.)))
            .px(px(if compact { 24. } else { 28. }))
            .py(px(if compact { 16. } else { 28. }))
            .rounded(px(22.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(if compact { 14. } else { 22. }))
                    .child(l.t(
                        "Как будете пользоваться Resona?",
                        "How will you use Resona?",
                    )),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .gap(px(12.))
                    .child(self.choice(Goal::Dictation, compact, cx))
                    .child(self.choice(Goal::Combined, compact, cx)),
            )
            .child(links)
    }

    fn setup_frame(&self, size: Size<Pixels>, body: Div, cx: &Context<Self>) -> Div {
        let p = self.setup_palette();
        let l = self.picker_language();
        let label = l.t("Язык интерфейса", "Interface language");
        let (trigger_wrapper, trigger_bounds) = picker_anchor(
            self.picker_trigger(Picker::Setup, p.button("language", label), cx)
                .h(px(32.))
                .px(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .child(icon(include_bytes!("../art/Globe.svg"), 17.).text_color(p.muted))
                .child(l.label())
                .child(icon(include_bytes!("../art/ChevronDown.svg"), 13.).text_color(p.muted)),
        );
        let trigger_wrapper = trigger_wrapper.flex().flex_none().mr(px(6.));
        let language = if self.language_list() {
            let mut rows = crate::picker::ExitRows::default();
            let options =
                div()
                    .id("setup-languages")
                    .role(Role::ListBox)
                    .aria_label(label)
                    .occlude()
                    .flex()
                    .flex_col()
                    .w(px(150.))
                    .p(px(4.))
                    .rounded(px(13.))
                    .bg(p.card)
                    .shadow(p.floating_shadow())
                    .on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
                        if !trigger_bounds.get().contains(&ev.position) {
                            app.set_language_list(false);
                            cx.notify();
                        }
                    }))
                    .children([Language::Ru, Language::En].into_iter().enumerate().map(
                        |(i, lang)| {
                            self.picker_option(
                                Picker::Setup,
                                i,
                                lang.code(),
                                p.button(lang.code(), lang.label()),
                                cx,
                            )
                            .aria_selected(lang == l)
                            .flex_none()
                            .h(px(32.))
                            .px(px(8.))
                            .justify_between()
                            .map(|option| {
                                rows.row(option, move |option| {
                                    option.child(lang.label()).when(lang == l, |el| {
                                        el.child(
                                            icon(include_bytes!("../art/Check.svg"), 15.)
                                                .text_color(p.ink),
                                        )
                                    })
                                })
                            })
                        },
                    ));
            trigger_wrapper
                .relative()
                .child(crate::picker::Panel::new(options).exit_rows(rows))
        } else {
            trigger_wrapper
        };
        let toolbar = div()
            .flex()
            .items_center()
            .h(px(52.))
            .w_full()
            .pl(px(if cfg!(windows) { 15. } else { 88. }))
            .pr(px(10.))
            .child(crate::style::move_area(p.mark(true)))
            .child(drag())
            .child(language)
            .when(cfg!(windows), |el| el.child(self.setup_buttons(cx)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.setup)
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .pb(px(if size.height <= px(530.) { 6. } else { 10. }))
                    .child(body),
            )
    }
}
