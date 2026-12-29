use super::*;
use crate::settings::{ACTION_HEIGHT, settings_stack};
use ModelId::*;
use std::{cell::Cell, rc::Rc};

pub(super) fn model_size(bytes: u64, l: Language) -> String {
    let (unit, factor) = if bytes >= 1_000_000_000 {
        (l.t("ГБ", "GB"), 1e9)
    } else {
        (l.t("МБ", "MB"), 1e6)
    };
    let n = bytes as f64 / factor;
    let mut value = if factor == 1e9 || n < 10. {
        format!("{n:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        format!("{n:.0}")
    };
    if matches!(l, Language::Ru | Language::Es | Language::Pt) {
        value = value.replace('.', ",");
    }
    format!("{value}\u{a0}{unit}")
}

fn native_models(l: Language) -> [(ModelId, &'static str, &'static str); 10] {
    [
        (Gigaam4,name(Gigaam4),l.t("Встречи и диктовка на русском и английском · Q8","Meetings and dictation in Russian and English · Q8")),
        (Tinyasr,name(Tinyasr),l.t("Диктовка на русском, английском и украинском · INT4","Russian, English and Ukrainian dictation · INT4")),
        (WhisperTurbo,name(WhisperTurbo),l.t("Быстрая многоязычная расшифровка и диктовка · Q5","Fast multilingual transcription and dictation · Q5")),
        (WhisperSmall,name(WhisperSmall),l.t("Для компьютеров с небольшим объёмом памяти · Q8","For low-memory devices · Q8")),
        (Whisper,name(Whisper),l.t("Расшифровка встреч и заметок · Q8","Meeting and note transcription · Q8")),
        (CohereNano,name(CohereNano),l.t("Диктовка на английском, испанском, португальском и китайском · Q8","English, Spanish, Portuguese and Chinese dictation · Q8")),
        (Parakeet,name(Parakeet),l.t("Диктовка на русском, английском и других языках · Q8","Dictation in Russian, English and other languages · Q8")),
        (Gigaam,name(Gigaam),l.t("Предыдущая версия","Legacy version")),
        (Sortformer,l.t("Голоса участников","Speaker separation"),l.t("Sortformer отмечает смену голоса в системном звуке и файлах без нумерации участников.","Sortformer detects voice changes in system audio and files without numbering speakers.")),
        (Silero,l.t("Пропускать тишину","Skip silence"),l.t("Silero VAD разделяет речь по паузам.","Silero VAD splits speech at pauses.")),
    ]
}

pub(super) fn speech_languages(l: Language) -> Vec<(&'static str, &'static str)> {
    LANGUAGES
        .into_iter()
        .zip([
            l.t("Русский", "Russian"),
            l.t("Английский", "English"),
            l.t("Украинский", "Ukrainian"),
            l.t("Китайский", "Chinese"),
            l.t("Испанский", "Spanish"),
            l.t("Португальский", "Portuguese"),
        ])
        .collect()
}

pub(super) fn language_summary(codes: &str, label: &SharedString) -> SharedString {
    if codes.split(',').count() >= 3 || (codes.contains(',') && label.chars().count() > 19) {
        codes.replace(',', ", ").to_uppercase().into()
    } else {
        label.clone()
    }
}

pub(super) fn row() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .min_w_0()
        .flex_none()
        .min_h(px(ACTION_HEIGHT))
        .gap(px(8.))
}
impl Resona {
    pub(super) fn model_hint(&self, heading: &'static str, hint: impl Into<SharedString>) -> Div {
        div()
            .flex_1()
            .min_w(px(144.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().font_weight(FontWeight::MEDIUM).child(heading))
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(self.palette.muted)
                    .child(hint.into()),
            )
    }

    pub(crate) fn model_picker_row(
        &self,
        rows: &mut crate::picker::ExitRows,
        option: Stateful<Div>,
        id: ModelId,
        kind: Kind,
        prefs: &Value,
        selected: bool,
    ) -> Stateful<Div> {
        let l = self.lang;
        let p = self.palette;
        let detail = model_rating(id, kind, prefs, l);
        let tag = if model_choices(prefs, kind).first() == Some(&id) {
            Some(l.t("Рекомендуем", "Recommended"))
        } else if kind == Kind::Dictation
            && id == Tinyasr
            && detail != l.t("Нет замера", "Not tested")
        {
            Some(l.t("Быстрее всех в тесте", "Fastest in test"))
        } else {
            None
        };
        let size = self
            .models
            .available()
            .iter()
            .find(|m| m.id == id && !m.installed)
            .map(|m| {
                if m.detached {
                    l.t("Из Resona", "From Resona").to_owned()
                } else if let Some(active) = self.models.transfer(id) {
                    format!("{}%", active.job.percent())
                } else {
                    model_size(m.bytes, l)
                }
            });
        let description = tag.map_or_else(|| detail.clone(), |tag| format!("{tag} · {detail}"));
        let option = option
            .min_h(px(56.))
            .py(px(8.))
            .aria_description(description);
        rows.row(option, move |option| {
            let header = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().min_w_0().child(name(id)))
                .when_some(tag, |row, tag| {
                    row.child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent)
                            .child(tag),
                    )
                })
                .child(div().flex_1())
                .when_some(size.clone(), |row, size| {
                    row.child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(size),
                    )
                });
            option
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(header)
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(p.muted)
                                .child(detail.clone()),
                        ),
                )
                .when(selected, |el| {
                    el.child(icon(include_bytes!("../../../art/Check.svg"), 14.).flex_none())
                })
        })
    }

    fn voice_menu(&self, menu: Menu, prefs: &Value, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let kind = if matches!(menu, Menu::Dictation | Menu::Language) {
            Kind::Dictation
        } else {
            Kind::Meeting
        };
        let model = selected(prefs, kind);
        let (heading, value, items): (&'static str, &str, Vec<(&'static str, &'static str)>) =
            match menu {
                Menu::Language => {
                    let mut languages = speech_languages(l);
                    languages.push(("auto", l.t("Автоопределение", "Auto-detect")));
                    (
                        l.t("Язык речи", "Speech language"),
                        checked_languages(prefs),
                        languages,
                    )
                }
                Menu::Insertion => (
                    l.t("Вставка диктовки", "Dictation insertion"),
                    prefs["dictationInsertion"].as_str().unwrap_or("instant"),
                    vec![
                        ("instant", l.t("Сразу", "Instantly")),
                        (
                            "animated",
                            l.t("Постепенно, по буквам", "Gradually, letter by letter"),
                        ),
                    ],
                ),
                Menu::Cloud => (
                    l.t("Модель OpenAI", "OpenAI model"),
                    prefs["cloudModel"].as_str().unwrap_or("whisper-1"),
                    vec![
                        ("whisper-1", "whisper-1"),
                        ("gpt-transcribe", "gpt-transcribe"),
                    ],
                ),
                Menu::Reminder => {
                    let value = match prefs["quietMinutes"].as_u64().unwrap_or(5) {
                        0 => "0",
                        2 => "2",
                        10 => "10",
                        15 => "15",
                        _ => "5",
                    };
                    (
                        l.t("Напоминание о тишине", "Silence reminder"),
                        value,
                        vec![
                            ("0", l.t("Выключено", "Off")),
                            ("2", l.t("Через 2 мин", "After 2 min")),
                            ("5", l.t("Через 5 мин", "After 5 min")),
                            ("10", l.t("Через 10 мин", "After 10 min")),
                            ("15", l.t("Через 15 мин", "After 15 min")),
                        ],
                    )
                }
                Menu::Dictation | Menu::Meeting => {
                    let mut ids = model_choices(prefs, kind);
                    if menu == Menu::Meeting {
                        ids.push(Openai);
                    }
                    let title = if menu == Menu::Meeting {
                        l.t("Встречи и заметки", "Meetings and notes")
                    } else {
                        l.t("Диктовка", "Dictation")
                    };
                    (
                        title,
                        model.as_str(),
                        ids.into_iter().map(|id| (id.as_str(), name(id))).collect(),
                    )
                }
            };
        if matches!(menu, Menu::Meeting | Menu::Dictation)
            && let Some(pending) = self
                .models
                .loading
                .iter()
                .find(|t| t.choose.contains(&kind))
        {
            return row()
                .child(self.model_hint(heading, name(pending.id)))
                .child(self.transfer_control(name(pending.id), &pending.job, Some(kind), cx));
        }
        let panel = &self.models.panel;
        let open = panel.menu == Some(menu);
        let trigger = panel.menu_trigger(menu, cx);
        let detail = match menu {
            Menu::Cloud => "",
            Menu::Language if model == Tinyasr => l.t(
                "TinyASR поддерживает русский, английский и украинский.",
                "TinyASR supports Russian, English and Ukrainian.",
            ),
            Menu::Language if value.contains(',') => l.t(
                "Список моделей учитывает все выбранные языки. При распознавании язык определяется автоматически.",
                "Models support all selected languages. The spoken language is detected automatically.",
            ),
            Menu::Language => l.t(
                "Выберите языки диктовки, встреч и заметок.",
                "Choose languages for dictation, meetings and notes.",
            ),
            Menu::Insertion => l.t(
                "Как вставлять готовый текст в приложение.",
                "How to insert the finished text into an app.",
            ),
            Menu::Reminder => l.t(
                "Если во время встречи долго не слышно речи.",
                "When no speech is detected during a meeting.",
            ),
            _ if model == Openai => l.t("Аудио отправляется в OpenAI", "Audio is sent to OpenAI"),
            _ if model == Gigaam => {
                l.t("Сейчас используется GigaAM v3", "Currently using GigaAM v3")
            }
            _ if self
                .models
                .available()
                .iter()
                .any(|m| m.id == model && m.detached) =>
            {
                l.t(
                    "Выберите модель, чтобы подключить",
                    "Select a model to reconnect it",
                )
            }
            _ if self
                .models
                .available()
                .iter()
                .any(|m| m.id == model && !m.installed) =>
            {
                l.t(
                    "Выберите модель, чтобы скачать",
                    "Select a model to download it",
                )
            }
            _ => l.t("На устройстве", "On device"),
        };
        let multiple = menu == Menu::Language;
        let checked = |key: &str| {
            if multiple {
                language_selected(value, key)
            } else {
                key == value
            }
        };
        let selected = items.iter().position(|(id, _)| checked(id));
        let label: SharedString = if multiple {
            items
                .iter()
                .filter_map(|(id, title)| checked(id).then_some(*title))
                .collect::<Vec<_>>()
                .join(", ")
                .into()
        } else {
            match selected {
                Some(i) => items[i].1,
                // A manual selection may be outside the recommendations after
                // switching the interface language with auto-detection enabled.
                None if matches!(menu, Menu::Meeting | Menu::Dictation) => name(model),
                None => l.t("Выберите модель", "Choose a model"),
            }
            .into()
        };
        let summary = if multiple {
            language_summary(value, &label)
        } else {
            label.clone()
        };
        let key_items = items.clone();
        let mut picker = div()
            .flex()
            .relative()
            .min_w_0()
            .flex_none()
            .h(px(ACTION_HEIGHT))
            .w(px(208.))
            .max_w_full()
            .child(
                p.control(("voice-picker", menu as usize), heading)
                    .role(Role::ComboBox)
                    .track_focus(trigger)
                    .aria_value(label)
                    .aria_expanded(open)
                    .justify_between()
                    .w_full()
                    .min_w_0()
                    .on_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                        app.voice_menu_key(menu, &key_items, selected, e, win, cx);
                    }))
                    .px(px(11.))
                    .h(px(ACTION_HEIGHT))
                    .map(|field| self.setting_field(field))
                    .when(open, |d| d.bg(p.field_hover()))
                    .hover(|s| s.bg(p.field_hover()))
                    .child(div().min_w_0().truncate().child(summary))
                    .child(crate::picker::chevron(open, p.muted))
                    .on_click(cx.listener(move |app, event: &ClickEvent, win, cx| {
                        if matches!(event, ClickEvent::Keyboard(_)) {
                            return;
                        }
                        let panel = &mut app.models.panel;
                        if open {
                            panel.close_menu(win, cx);
                        } else {
                            panel.menu_trigger(menu, cx).focus(win, cx);
                            panel.menu_cursor.reset(selected.unwrap_or(0));
                            panel.open_menu(menu);
                        }
                        cx.notify();
                    })),
            );
        if open {
            let mut rows = crate::picker::ExitRows::default();
            let trigger_bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
            let bounds = trigger_bounds.clone();
            picker = picker.on_children_prepainted(move |children, _, _| {
                bounds.set(children.first().copied());
            });
            let model_picker = matches!(menu, Menu::Meeting | Menu::Dictation);
            let options = crate::picker::option_list()
                .id(("voice-options", menu as usize))
                .role(Role::ListBox)
                .aria_label(heading)
                .occlude()
                .bg(p.popup_surface(28.))
                .shadow(p.floating_shadow())
                .p(px(4.))
                .rounded(px(13.))
                .w(px(if model_picker {
                    362.
                } else if multiple {
                    232.
                } else {
                    208.
                }))
                .on_mouse_down_out(cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    if !trigger_bounds
                        .get()
                        .is_some_and(|bounds| bounds.contains(&e.position))
                        && app.models.panel.menu == Some(menu)
                    {
                        app.models.panel.menu = None;
                        cx.notify();
                    }
                }))
                .children(items.into_iter().enumerate().map(|(index, (key, title))| {
                    let selected = checked(key);
                    let last = multiple && key == value && key != "auto";
                    let alternative = (multiple && !model.supports_language(key))
                        .then(|| l.t("Другая модель", "Different model"));
                    let active = index == panel.menu_cursor.index;
                    let option = p
                        .menu_item(("voice-option", index), title)
                        .aria_selected(selected)
                        .role(Role::ListBoxOption)
                        .tab_stop(false)
                        .justify_start()
                        .px(px(9.))
                        .min_w_0()
                        .flex_none()
                        .when(selected, |el| el.bg(p.active))
                        .when(last, |el| {
                            el.cursor_default().opacity(0.7).aria_description(l.t(
                                "Выберите хотя бы один язык.",
                                "Select at least one language.",
                            ))
                        })
                        .when_some(alternative, |el, hint| el.aria_description(hint))
                        .when(active, |el| el.aria_active_descendant().bg(p.menu_hover()));
                    if model_picker && let Ok(id) = key.parse() {
                        self.model_picker_row(&mut rows, option, id, kind, prefs, selected)
                    } else {
                        rows.row(option.min_h(px(34.)).py(px(4.)), move |option| {
                            option
                                .child(div().flex_1().min_w_0().child(title))
                                .when_some(alternative, |option, hint| {
                                    option.child(
                                        div().text_size(px(12.)).text_color(p.muted).child(hint),
                                    )
                                })
                                .when(selected, |el| {
                                    el.child(
                                        icon(include_bytes!("../../../art/Check.svg"), 14.)
                                            .flex_none(),
                                    )
                                })
                        })
                    }
                    .on_mouse_down(MouseButton::Left, |_, win, cx| {
                        win.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.activate_voice_option(menu, index, key, win, cx);
                    }))
                }));
            let menu_panel = panel.menu_cursor.panel(options, p.ink);
            picker = picker.child(if multiple {
                menu_panel.align_right().immediate()
            } else if model_picker {
                // A dismissed model list must not be replayed over a language
                // list opened on the next frame.
                menu_panel.immediate()
            } else {
                menu_panel.exit_rows(rows)
            });
        }
        let row = if detail.is_empty() {
            row().child(heading)
        } else {
            row().child(self.model_hint(heading, detail))
        };
        let id = match menu {
            Menu::Language => "voice-language",
            Menu::Meeting => "voice-meeting",
            Menu::Dictation => "voice-dictation",
            Menu::Insertion => "voice-insertion",
            Menu::Reminder => "voice-reminder",
            Menu::Cloud => "voice-cloud",
        };
        row.child(self.appearance.observe(id, picker))
    }

    fn probe_control(&self, id: ModelId, cx: &Context<Self>) -> Stateful<Div> {
        let l = self.lang;
        let p = self.palette;
        let running = self
            .models
            .panel
            .probe
            .as_ref()
            .is_some_and(|(active, _)| *active == id);
        let label = if running {
            l.t("Проверка…", "Testing…").to_owned()
        } else {
            format!("{} {}", l.t("Проверить", "Test"), name(id))
        };
        let disabled = self.voice_blocked() || id == Openai && self.profile.library.is_preview();
        p.control(("test-model", id as usize), label.clone())
            .tooltip(crate::appearance::hint(label, p))
            .h(px(ACTION_HEIGHT))
            .px(px(10.))
            .map(|field| self.setting_field(field))
            .when(running, |el| {
                el.child(icon(include_bytes!("../../../art/Clock.svg"), 16.))
                    .child(l.t("Проверка…", "Testing…"))
            })
            .when(!running, |el| {
                el.child(icon(include_bytes!("../../../art/AudioLines.svg"), 16.))
                    .child(l.t("Проверить", "Test"))
            })
            .when(disabled, |el| {
                el.cursor_default().opacity(0.45).tab_stop(false)
            })
            .when(!disabled, |el| {
                el.hover(|s| s.bg(p.field_hover()))
                    .on_click(cx.listener(move |app, _, _, cx| app.voice_check(id, cx)))
            })
    }

    fn voice_report(&self, id: ModelId) -> Option<Div> {
        if self
            .models
            .panel
            .probe
            .as_ref()
            .is_some_and(|(active, _)| *active == id)
        {
            return Some(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(self.palette.muted)
                    .child(self.lang.t("Проверяем модель…", "Testing the model…")),
            );
        }
        let (_, ok, msg) = self
            .models
            .panel
            .report
            .as_ref()
            .filter(|(target, _, _)| *target == id)?;
        Some(
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(if *ok {
                    self.palette.accent
                } else {
                    rgb(0xd74242).into()
                })
                .child(msg.clone()),
        )
    }

    fn voice_cloud(&self, prefs: &Value, cx: &Context<Self>) -> Option<Div> {
        if prefs["meeting"] != "openai" {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_none()
                .min_w_0()
                .flex_col()
                .gap(px(6.))
                .child(self.provider_voice_key_row(self.probe_control(Openai, cx), cx))
                .child(self.voice_menu(Menu::Cloud, prefs, cx))
                .children(self.voice_report(Openai)),
        )
    }

    pub(super) fn model_confirm(&self, change: Change, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let (description, confirm) = match change {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Change::Cuda => (
                l.t(
                    "Удалить CUDA? Пакет будет перемещён в корзину.",
                    "Remove CUDA? The pack will move to the trash.",
                )
                .to_owned(),
                l.t("Удалить", "Delete"),
            ),
            Change::Download(_, id) => {
                let size = model_size(id.spec().map_or(0, |spec| spec.bytes), l);
                let label = l.t("Скачать", "Download");
                (format!("{label} {} · {size}?", name(id)), label)
            }
            Change::Remove(m) => {
                let label = if m.borrowed {
                    l.t("Отключить", "Disconnect")
                } else {
                    l.t("Удалить", "Delete")
                };
                let detail = if m.borrowed {
                    l.t(
                        "Файл в обычной Resona сохранится.",
                        "The file in Resona will be kept.",
                    )
                } else {
                    l.t(
                        "Файл будет перемещён в корзину.",
                        "The file will move to the trash.",
                    )
                };
                (format!("{label} {}? {detail}", name(m.id)), label)
            }
        };
        let cancel = l.t("Отмена", "Cancel");
        div()
            .id("model-confirm")
            .map(|d| crate::motion::popup(d, "model-confirm-motion", 0.5, 0., 0.05))
            .mt(px(12.))
            .role(Role::AlertDialog)
            .shadow(vec![p.floating_edge()])
            .aria_label(description.clone())
            .bg(p.active)
            .p(px(8.))
            .rounded(px(17.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(div().flex_1().min_w(px(180.)).pl(px(4.)).child(description))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(5.))
                    .child(
                        p.control("voice-cancel", cancel)
                            .map(|field| self.setting_field(field))
                            .hover(|s| s.bg(p.field_hover()))
                            .h(px(ACTION_HEIGHT))
                            .px(px(11.))
                            .child(cancel)
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.models.panel.confirm = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        p.control("voice-confirm", confirm)
                            .h(px(ACTION_HEIGHT))
                            .px(px(11.))
                            .map(|field| self.setting_field(field))
                            .hover(|s| s.bg(p.field_hover()))
                            .child(confirm)
                            .on_click(cx.listener(|app, _, _, cx| app.confirm_voice(cx))),
                    ),
            )
    }

    fn voice_local(
        &self,
        info: ModelInfo,
        title: &'static str,
        desc: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let id = info.id;
        let p = self.palette;
        let l = self.lang;
        let size = model_size(info.bytes, l);
        let suffix = if info.borrowed || info.detached {
            l.t(" · Из Resona", " · From Resona")
        } else {
            ""
        };
        let mut block = row().child(self.model_hint(title, format!("{desc} · {size}{suffix}")));
        if let Some(active) = self.models.transfer(id) {
            block = block.child(self.transfer_control(name(id), &active.job, None, cx));
        } else if info.installed {
            let disabled = self.voice_blocked();
            let label = if info.borrowed {
                l.t("Отключить", "Disconnect")
            } else {
                l.t("Удалить", "Delete")
            };
            let controls = div()
                .flex()
                .items_center()
                .flex_wrap()
                .max_w_full()
                .gap(px(12.))
                .child(self.probe_control(id, cx))
                .when(
                    self.voice_value("meeting") == id.as_str()
                        || self.voice_value("dictation") == id.as_str(),
                    |el| {
                        el.child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .items_center()
                                .text_color(p.ink)
                                .child(icon(include_bytes!("../../../art/Check.svg"), 15.))
                                .child(l.t("Выбрано", "Selected")),
                        )
                    },
                )
                .when(matches!(id, Silero | Sortformer), |el| {
                    let key = if id == Silero { "silence" } else { "separate" };
                    let checked = self.voice_value(key) != false;
                    el.child(
                        self.switch_control(key, title, checked)
                            .tooltip(crate::appearance::hint(title, p))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.stage_voice(json!({(key):!checked}), cx)
                            })),
                    )
                })
                .child(
                    p.control(
                        ("remove-model", id as usize),
                        format!("{label} {}", name(id)),
                    )
                    .h(px(ACTION_HEIGHT))
                    .px(px(10.))
                    .tooltip(crate::appearance::hint(format!("{label} {}", name(id)), p))
                    .map(|field| self.setting_field(field))
                    .when(!info.borrowed, |el| {
                        el.child(
                            icon(include_bytes!("../../../art/Trash2.svg"), 15.)
                                .text_color(p.muted),
                        )
                    })
                    .child(label)
                    .when(disabled, |el| {
                        el.opacity(0.45).cursor_default().tab_stop(false)
                    })
                    .when(!disabled, |el| {
                        el.hover(|s| s.bg(p.field_hover())).on_click(cx.listener(
                            move |app, _, _, cx| {
                                app.models.panel.confirm = Some(Change::Remove(info));
                                cx.notify();
                            },
                        ))
                    }),
                );
            let id = match id {
                Silero => "silero-actions",
                Sortformer => "sortformer-actions",
                Tinyasr => "tinyasr-actions",
                _ => "voice-actions",
            };
            block = block.child(self.appearance.observe(id, controls));
        } else {
            let label = if info.detached {
                l.t("Подключить", "Connect")
            } else {
                l.t("Скачать", "Download")
            };
            let disabled = self.erase.busy() || self.models.panel.removing.is_some();
            block = block.child(
                p.control(("get-model", id as usize), format!("{label} {}", name(id)))
                    .h(px(ACTION_HEIGHT))
                    .px(px(10.))
                    .map(|field| self.setting_field(field))
                    .child(icon(include_bytes!("../../../art/Download.svg"), 15.))
                    .child(label)
                    .when(disabled, |el| {
                        el.opacity(0.45).cursor_default().tab_stop(false)
                    })
                    .when(!disabled, |el| {
                        el.hover(|s| s.bg(p.field_hover())).on_click(
                            cx.listener(move |app, _, _, cx| app.download_for(id, None, cx)),
                        )
                    }),
            );
        }
        let mut group = div()
            .flex()
            .flex_col()
            .child(block)
            .children(self.voice_report(id));
        if let Some(change @ Change::Remove(m)) = self.models.panel.confirm
            && m.id == id
        {
            group = group.child(self.model_confirm(change, cx));
        }
        group
    }

    pub fn voice(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let prefs = self.voice_values();
        let inputs = self
            .display_group()
            .child(self.microphone_settings(cx))
            .children(self.headset_hint())
            .child(self.voice_menu(Menu::Language, &prefs, cx));
        let mut models = self
            .display_group()
            .child(self.voice_menu(Menu::Dictation, &prefs, cx))
            .child(self.voice_menu(Menu::Insertion, &prefs, cx))
            .child(self.voice_menu(Menu::Meeting, &prefs, cx))
            .children(self.voice_cloud(&prefs, cx));
        if let Some(change @ Change::Download(..)) = self.models.panel.confirm {
            models = models.child(self.model_confirm(change, cx));
        }
        let auto = l.t("Авторасшифровка", "Automatic transcription");
        let enabled = self.voice_value("autoTranscribe") == true;
        let detail = l.t(
            "После записи или импорта. Вручную можно запустить из карточки.",
            "After recording or import. You can also start it from the recording.",
        );
        let models = models.child(
            self.appearance.observe(
                "voice-auto",
                row().child(self.model_hint(auto, detail)).child(
                    self.switch_control("autoTranscribe", auto, enabled)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.stage_voice(json!({"autoTranscribe":!enabled}), cx)
                        })),
                ),
            ),
        );
        let mut local = self.display_group();
        let mut features = self.display_group();
        let mut catalog = native_models(l);
        let dictation = model_choices(&prefs, Kind::Dictation);
        let meeting = model_choices(&prefs, Kind::Meeting);
        let speech = catalog.partition_point(|(id, _, _)| !matches!(id, Silero | Sortformer));
        catalog[..speech].sort_by_key(|(id, _, _)| {
            !self
                .models
                .available()
                .iter()
                .any(|m| m.id == *id && m.installed)
        });
        for (id, title, desc) in catalog {
            if let Some(&info) = self.models.available().iter().find(|m| m.id == id)
                && (info.installed
                    || self.models.transfer(id).is_some()
                    || matches!(id, Silero | Sortformer)
                    || dictation.contains(&id)
                    || meeting.contains(&id))
            {
                let item = self.voice_local(info, title, desc, cx);
                if matches!(id, Silero | Sortformer) {
                    features = features.child(item);
                } else {
                    local = local.child(item);
                }
            }
        }
        let features = features.child(self.voice_menu(Menu::Reminder, &prefs, cx));
        #[cfg(all(windows, target_arch = "x86_64"))]
        let features = features.children(self.cuda_controls(cx));
        settings_stack()
            .capture_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape"
                    && (app.models.panel.close_menu(win, cx)
                        || app.models.panel.confirm.take().is_some())
                {
                    win.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                self.settings_section(l.t("Ввод и язык", "Input and language"), None)
                    .child(inputs),
            )
            .child(
                self.settings_section(l.t("Модели речи", "Speech models"), None)
                    .id("voice-speech-models")
                    .anchor_scroll(Some(self.model_anchor()))
                    .child(models),
            )
            .child(
                self.settings_section(l.t("Локальные модели", "Local models"), None)
                    .child(local),
            )
            .child(
                self.settings_section(l.t("Дополнительные функции", "Additional features"), None)
                    .child(features),
            )
    }
}
