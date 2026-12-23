use super::*;
use crate::scrollbar::GUTTER;
use std::time::Duration;

impl Resona {
    fn support_button(
        &self,
        slot: usize,
        label: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = ("support", slot);
        let button = if matches!(slot, 0 | 2..=5 | 8) {
            self.palette.button(id, label)
        } else {
            self.palette.secondary_button(id, label)
        };
        button
            .track_focus(&self.support.buttons[slot])
            .flex_none()
            .on_click(cx.listener(move |app, _, win, cx| app.support_action(slot, win, cx)))
    }

    fn help_choices(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let choices: [(&str, &str, &'static [u8]); 2] = [
            (
                l.t("Диктовка", "Dictation"),
                l.t(
                    "Говорите, и текст появится там, где стоит курсор.",
                    "Speak to type wherever your cursor is.",
                ),
                include_bytes!("../../art/Mic.svg"),
            ),
            (
                l.t("Звук встреч", "Meeting audio"),
                l.t(
                    "Проверьте микрофон и звук собеседников.",
                    "Check your microphone and the audio from other people.",
                ),
                include_bytes!("../../art/AudioLines.svg"),
            ),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, hint, art))| {
                        self.support_button(i, label, cx)
                            .aria_description(hint)
                            .px(px(14.))
                            .py(px(14.))
                            .gap(px(12.))
                            .rounded(px(14.))
                            .child(icon(art, 20.).text_color(p.accent))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_size(px(14.))
                                            .line_height(px(22.))
                                            .child(label),
                                    )
                                    .child(div().text_color(p.muted).child(hint)),
                            )
                            .child(
                                icon(include_bytes!("../../art/ChevronRight.svg"), 16.)
                                    .text_color(p.muted),
                            )
                    }),
            )
    }

    fn documents(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let labels = [
            l.t("Руководство", "Guide"),
            l.t("Установка", "Installation"),
        ];
        div()
            .mt(px(14.))
            .rounded(px(14.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(9.))
            .py(px(9.))
            .bg(p.ink.opacity(0.05))
            .flex_none()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(l.t("Документы", "Documents")),
            )
            .child(
                self.appearance.observe(
                    "help-documents",
                    div().flex().flex_none().gap(px(6.)).children(
                        labels.into_iter().enumerate().map(|(index, name)| {
                            self.support_button(6 + index, name, cx)
                                .h(px(34.))
                                .px(px(9.))
                                .rounded(px(8.))
                                .gap(px(4.))
                                .child(name)
                                .child(
                                    icon(include_bytes!("../../art/ArrowUpRight.svg"), 14.)
                                        .text_color(p.muted),
                                )
                        }),
                    ),
                ),
            )
    }

    fn support_check(&self, slot: usize, cx: &Context<Self>) -> Stateful<Div> {
        let check = self.lang.t("Проверить обновления", "Check for updates");
        self.support_button(slot, check, cx)
            .h(px(34.))
            .px(px(10.))
            .gap(px(6.))
            .child(icon(include_bytes!("../setup/access/RefreshCw.svg"), 15.))
            .child(check)
    }

    fn help_about(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let notes = l.t("Что нового", "What’s new");
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(p.mark(true))
            .child(div().text_color(p.muted).child(version()))
            .child(
                self.appearance.observe(
                    "help-about",
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            self.support_button(0, notes, cx)
                                .h(px(34.))
                                .px(px(10.))
                                .child(notes),
                        )
                        .child(self.support_check(1, cx)),
                ),
            )
    }

    fn support_topics(
        &self,
        mut body: Stateful<Div>,
        opened: Option<usize>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        for (i, (name, answer)) in topics(l).into_iter().enumerate() {
            let expanded = opened == Some(i);
            let image: &'static [u8] = if expanded {
                include_bytes!("../../art/ChevronUp.svg")
            } else {
                include_bytes!("../../art/ChevronDown.svg")
            };
            let row = div()
                .flex()
                .flex_col()
                .flex_none()
                .rounded(px(10.))
                .hover(|s| s.bg(p.ink.opacity(0.045)))
                .child(
                    self.support_button(i, name, cx)
                        .aria_expanded(expanded)
                        .w_full()
                        .h(px(38.))
                        .px(px(9.))
                        .font_weight(FontWeight::MEDIUM)
                        .justify_between()
                        .child(name)
                        .child(icon(image, 15.).text_color(p.muted)),
                )
                .when(expanded, |row| {
                    let answer = div()
                        .px(px(9.))
                        .pt(px(2.))
                        .pb(px(10.))
                        .text_color(p.muted)
                        .child(answer);
                    if resona_platform::preferences::current().reduce_motion {
                        row.child(answer)
                    } else {
                        row.child(answer.with_animation(
                            ("help-answer", i),
                            Animation::new(Duration::from_millis(160)),
                            |el, progress| el.opacity(progress),
                        ))
                    }
                });
            body = body.child(row);
        }
        let about = version();
        body.child(self.documents(cx)).child(
            self.appearance.observe(
                "help-version",
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(8.))
                    .mt(px(14.))
                    .pl(px(9.))
                    .flex_none()
                    .child(
                        self.support_button(8, about.clone(), cx)
                            .h(px(34.))
                            .text_color(p.muted)
                            .aria_description(l.t("О программе", "About"))
                            .child(about),
                    )
                    .child(self.support_check(9, cx)),
            ),
        )
    }

    pub(crate) fn support_body(&self, frame: Div, viewport: Stateful<Div>) -> Div {
        self.support
            .scrollbar
            .wrap(frame, viewport, &self.support.scroll, self.palette.ink)
    }

    pub fn help_modal(&self, size: Size<Pixels>, cx: &Context<Self>) -> Option<Div> {
        if self.help == Help::Closed {
            return None;
        }
        let l = self.lang;
        let p = self.palette;
        let title = self.help.title(l);
        let setup = self.help == Help::Setup;
        let width = match self.help {
            Help::Setup => 516.,
            Help::Updates => 492.,
            _ => 450.,
        };
        let scroll = div()
            .id("help-scroll")
            .w_full()
            .flex()
            .flex_col()
            .pr(GUTTER);
        let body = match self.help {
            Help::Closed => unreachable!(),
            Help::Topics(opened) => {
                self.support_body(div().mr(-GUTTER), self.support_topics(scroll, opened, cx))
            }
            Help::Setup => self.support_body(
                div().mr(-GUTTER),
                scroll.child(self.help_choices(cx).flex_none()),
            ),
            Help::About => self.support_body(
                div().mr(-GUTTER),
                scroll.child(self.help_about(cx).flex_none()),
            ),
            Help::Updates => self.updates_panel(cx),
            Help::WhatsNew => self.whats_new(cx),
        };
        let panel = div()
            .id("help-panel")
            .role(Role::Dialog)
            .aria_label(title.clone())
            .track_focus(&self.support.root)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(cx.listener(Self::support_key))
            .flex()
            .flex_col()
            .occlude()
            .w(px(width).min(size.width - px(32.)))
            .max_h(size.height - px(36.))
            .rounded(px(22.))
            .bg(p.card)
            .p(px(if setup { 22. } else { 18. }))
            .gap(px(if setup { 14. } else { 12. }))
            .shadow(p.floating_shadow())
            .text_size(px(13.))
            .line_height(px(20.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                self.appearance.observe(
                    "help-header",
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .flex_none()
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(16.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            p.icon_button("close-help", l.t("Закрыть", "Close"))
                                .track_focus(&self.support.close)
                                .size(px(30.))
                                .flex_none()
                                .child(
                                    icon(include_bytes!("../../art/X.svg"), 16.)
                                        .text_color(p.muted),
                                )
                                .on_click(cx.listener(|app, _, win, cx| {
                                    app.close_help(win, cx);
                                })),
                        ),
                ),
            )
            .child(body);
        Some(
            self.appearance.observe(
                "support-dialog",
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
                    .bg(self.palette.scrim())
                    .map(crate::motion::shade)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, win, cx| {
                            app.close_help(win, cx);
                        }),
                    )
                    .child(self.palette.enter("help-view-dialog", panel, 200)),
            ),
        )
    }
}
