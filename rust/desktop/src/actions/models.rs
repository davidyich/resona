use super::{Action, Confirm};
use crate::{
    Resona,
    models::name,
    speech::{model_rating, selected},
    style::icon,
};
use gpui::{prelude::*, *};
use resona_audio::{
    Kind,
    speech::{ModelId, ModelInfo},
};
use resona_library::Entry;
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(crate) struct ModelMenu {
    anchor: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
}

impl ModelMenu {
    pub(crate) fn trigger(
        open: Option<&Self>,
        button: Stateful<Div>,
        cx: &Context<Resona>,
        show: impl Fn(&mut Resona, Self, &mut Window, &mut Context<Resona>) + 'static,
    ) -> Div {
        let anchor = open.map(|m| m.anchor.clone()).unwrap_or_default();
        let bounds = anchor.clone();
        div()
            .flex_none()
            .on_children_prepainted(move |children, _, _| bounds.set(children[0]))
            .child(button.aria_expanded(open.is_some()).on_click(cx.listener(
                move |app, _, win, cx| {
                    show(
                        app,
                        Self {
                            anchor: anchor.clone(),
                            ..Default::default()
                        },
                        win,
                        cx,
                    )
                },
            )))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Choices {
    selected: Option<ModelId>,
    available: Vec<ModelId>,
}

fn choices(prefs: &Value, models: &[ModelInfo], dictation: bool) -> Choices {
    use ModelId::*;
    let kind = if dictation {
        Kind::Dictation
    } else {
        Kind::Meeting
    };
    let saved = selected(prefs, kind);
    if dictation {
        return Choices {
            selected: Some(saved),
            available: Vec::new(),
        };
    }
    let mut available = crate::speech::model_choices(prefs, kind);
    available.retain(|id| models.iter().any(|m| m.id == *id && m.installed));
    if saved == Openai
        && prefs["keys"]["openai"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    {
        available.push(Openai);
    }
    let selected = available
        .iter()
        .copied()
        .find(|&id| id == saved)
        .or_else(|| available.first().copied());
    Choices {
        selected,
        available,
    }
}

impl Resona {
    fn transcription_choices(&self, e: &Entry) -> Choices {
        choices(
            self.profile.library.settings(),
            self.models.available(),
            e.kind == "dictation",
        )
    }

    pub fn request_transcription(&mut self, id: &str, win: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.profile.library.get(id).filter(|e| !self.locked(e)) else {
            return;
        };
        let Some(model) = self.transcription_choices(e).selected else {
            self.open_settings(crate::settings::Tab::Voice, cx);
            return;
        };
        self.request_with_model(id, model, win, cx);
    }

    fn request_with_model(
        &mut self,
        id: &str,
        model: ModelId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.profile.library.get(id).filter(|e| !self.locked(e)) else {
            return;
        };
        if e.segments.is_empty() && e.kind != "dictation" {
            if self.commit_inline(cx) && self.flush_note(cx) {
                self.transcribe_with_model(id.to_owned(), model, cx);
            }
        } else {
            self.confirm_entry(id, Action::Retry(model), win, cx);
        }
    }

    pub(crate) fn transcription_buttons(&self, e: &Entry, narrow: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let options = self.transcription_choices(e);
        let setup = options.selected.is_none();
        let again = !e.segments.is_empty();
        let label = if setup {
            l.t("Настроить модель", "Set up model")
        } else if again {
            l.t("Расшифровать снова", "Transcribe again")
        } else {
            l.t("Расшифровать", "Transcribe")
        };
        let image = if again && !setup {
            include_bytes!("../../art/RotateCcw.svg").as_slice()
        } else {
            include_bytes!("../../art/AudioLines.svg").as_slice()
        };
        let id = e.id.clone();
        let locked = self.locked(e);
        let menu = !locked && options.available.len() > 1;
        let button = p
            .secondary_action(p.control("transcribe", label), !locked)
            .h(px(34.))
            .flex_none()
            .when_some(options.selected, |el, id| el.aria_description(name(id)))
            .when(menu, |el| el.rounded_r(px(3.)))
            .when(narrow, |el| el.w(px(34.)))
            .child(icon(image, 14.))
            .when(!narrow, |el| {
                let text = if options.selected == Some(ModelId::Openai) {
                    format!("{label} · OpenAI")
                } else {
                    label.into()
                };
                el.px(px(10.)).child(text)
            })
            .when(!locked, |el| {
                el.on_click(
                    cx.listener(move |app, _, win, cx| app.request_transcription(&id, win, cx)),
                )
            });
        let id = e.id.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(button)
            .when(menu, |row| {
                let open = self.confirm.as_ref().and_then(|c| match &c.action {
                    Action::Pick(menu) if c.id == id => Some(menu),
                    _ => None,
                });
                row.child(ModelMenu::trigger(
                    open,
                    p.secondary_button(
                        "transcribe-with",
                        l.t("Расшифровать с помощью…", "Transcribe with…"),
                    )
                    .size(px(34.))
                    .rounded_l(px(3.))
                    .child(icon(include_bytes!("../../art/ChevronDown.svg"), 14.)),
                    cx,
                    move |app, menu, win, cx| app.confirm_entry(&id, Action::Pick(menu), win, cx),
                ))
            })
    }

    pub(crate) fn import_models(&self) -> (Option<ModelId>, Vec<ModelId>) {
        let options = choices(
            self.profile.library.settings(),
            self.models.available(),
            false,
        );
        (options.selected, options.available)
    }

    pub(crate) fn import_model_menu(&self, menu: &ModelMenu, cx: &Context<Self>) -> Option<Div> {
        self.model_options(None, menu, cx)
    }

    pub(super) fn model_menu(
        &self,
        dialog: &Confirm,
        menu: &ModelMenu,
        cx: &Context<Self>,
    ) -> Option<Div> {
        self.model_options(Some(dialog), menu, cx)
    }

    fn model_options(
        &self,
        dialog: Option<&Confirm>,
        menu: &ModelMenu,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let l = self.lang;
        let p = self.palette;
        let choices = if let Some(dialog) = dialog {
            self.transcription_choices(self.profile.library.get(&dialog.id)?)
        } else {
            choices(
                self.profile.library.settings(),
                self.models.available(),
                false,
            )
        };
        let imports = dialog.is_none();
        let label = l.t("Расшифровать с помощью…", "Transcribe with…");
        let mut rows = crate::picker::ExitRows::default();
        let body = crate::picker::option_list()
            .id("entry-model-options")
            .w(px(332.))
            .bg(p.card)
            .role(Role::ListBox)
            .aria_label(label)
            .occlude()
            .shadow(p.floating_shadow())
            .p(px(5.))
            .rounded(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(
                choices
                    .available
                    .into_iter()
                    .enumerate()
                    .map(|(index, model)| {
                        let selected = Some(model) == choices.selected;
                        let glyph = if selected {
                            include_bytes!("../../art/Check.svg").as_slice()
                        } else {
                            include_bytes!("../../art/AudioLines.svg").as_slice()
                        };
                        let rating =
                            model_rating(model, Kind::Meeting, self.profile.library.settings(), l);
                        let target = dialog.map(|d| (d.id.clone(), d.revision));
                        p.menu_item(("entry-model", index), name(model))
                            .role(Role::ListBoxOption)
                            .aria_selected(selected)
                            .aria_description(rating.clone())
                            .h(px(56.))
                            .flex_none()
                            .justify_start()
                            .px(px(10.))
                            .gap(px(10.))
                            .map(|option| {
                                rows.row(option, move |option| {
                                    option
                                        .child(icon(glyph, 16.).text_color(if selected {
                                            p.ink
                                        } else {
                                            p.muted
                                        }))
                                        .child(
                                            div().flex().flex_col().child(name(model)).child(
                                                div()
                                                    .text_size(px(12.))
                                                    .line_height(px(18.))
                                                    .text_color(p.muted)
                                                    .child(rating.clone()),
                                            ),
                                        )
                                })
                            })
                            .on_click(cx.listener(move |app, _, win, cx| {
                                let Some((id, revision)) = &target else {
                                    app.close_import_dialog(win, cx);
                                    app.transcribe_imports(model, cx);
                                    return;
                                };
                                app.close_confirm(win, cx);
                                if !app.profile.library.get(id).is_some_and(|e| {
                                    e.updated_at == *revision
                                        && app.transcription_choices(e).available.contains(&model)
                                }) {
                                    app.error = Some(
                                        l.t(
                                            "Запись или модель изменилась. Выберите модель заново.",
                                            "Recording or model changed. Choose a model again.",
                                        )
                                        .into(),
                                    );
                                    cx.notify();
                                    return;
                                }
                                app.request_with_model(id, model, win, cx);
                            }))
                    }),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, win, cx| {
                        if imports {
                            app.close_import_dialog(win, cx);
                        } else {
                            app.close_confirm(win, cx);
                        }
                    }),
                )
                .child(
                    crate::picker::Panel::new(body)
                        .exit_rows(rows)
                        .at(menu.anchor.clone())
                        .frame(self.appearance.observe("transcription-model-menu", div()))
                        .align_right()
                        .limit(px(310.))
                        .track(&menu.scroll, &menu.indicator, p.ink),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelId::*, ModelInfo, choices};
    use serde_json::json;
    #[test]
    fn only_installed_meeting_models_and_explicit_cloud_are_offered() {
        let mut settings = json!({"meeting":"whisper","dictation":"parakeet","uiLanguage":"en","language":"auto","keys":{"openai":"mock"}});
        let all = [
            Gigaam,
            Gigaam4,
            WhisperTurbo,
            Whisper,
            Parakeet,
            Silero,
            Sortformer,
            Openai,
        ]
        .map(|id| ModelInfo {
            id,
            bytes: 42,
            installed: true,
            borrowed: false,
            detached: false,
        });
        let list = choices(&settings, &all, false);
        assert_eq!(list.available, [WhisperTurbo, Gigaam4, Whisper]);
        assert_eq!(list.selected, Some(Whisper));
        assert_eq!(choices(&settings, &all, true).selected, Some(Parakeet));
        assert_eq!(choices(&settings, &[], false).selected, None);
        settings["meeting"] = "openai".into();
        settings["language"] = "ru".into();
        let list = choices(&settings, &all, false);
        assert_eq!(list.available, [Gigaam4, WhisperTurbo, Whisper, Openai]);
        assert_eq!(list.selected, Some(Openai));
        settings["keys"]["openai"] = "  ".into();
        assert_eq!(choices(&settings, &all, false).selected, Some(Gigaam4));
        assert_eq!(choices(&settings, &[], false).selected, None);
    }
}
