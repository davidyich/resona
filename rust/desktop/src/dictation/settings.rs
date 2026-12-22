use super::{Bindings, Editing, MEETING_KEYS};
use crate::{
    Resona,
    settings::{ACTION_HEIGHT, GROUP_GAP, settings_stack},
    style::icon,
};
use gpui::{prelude::*, *};
use resona_dictation::{PLATFORM, collide};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[cfg(all(test, windows))]
mod render_test;

impl Resona {
    pub(crate) fn capturing_shortcut(&self) -> bool {
        self.dictation.editing.is_some()
    }

    fn begin_key_capture(&mut self, mode: Editing, window: &mut Window, cx: &mut Context<Self>) {
        if self.access_disabled() || self.shortcuts_reserved() {
            return;
        }
        self.end_key_capture(cx);
        window.focus(&self.focus, cx);
        self.dictation.editing = Some(mode);
        self.dictation.capture_deadline = Some(Instant::now() + Duration::from_secs(20));
        self.dictation.native_capture = !matches!(mode, Editing::Meeting(_))
            && self.effective_bindings().listen
            && self.shortcut_ready();
        let result = if self.dictation.native_capture {
            self.dictation.keys.capture()
        } else {
            self.dictation
                .meetings
                .capture(true)
                .and_then(|_| self.dictation.keys.configure(false, "", ""))
        };
        if let Err(e) = result {
            self.error = Some(e.to_string());
            self.end_key_capture(cx);
        }
        cx.notify();
    }

    pub(crate) fn end_key_capture(&mut self, cx: &mut Context<Self>) {
        if self.dictation.editing.take().is_none() {
            return;
        }
        self.dictation.capture_deadline = None;
        self.dictation.native_capture = false;
        self.dictation.keys.cancel_capture();
        if let Err(e) = self.dictation.meetings.capture(false) {
            self.error = Some(e.to_string());
        }
        self.dictation.active = None;
        cx.notify();
    }

    pub(super) fn complete_capture(&mut self, value: Option<String>, cx: &mut Context<Self>) {
        let Some(mode) = self.dictation.editing else {
            return;
        };
        self.end_key_capture(cx);
        if let Some(value) = value {
            self.save_binding(mode, value, cx);
        }
    }

    fn shortcut_error(&self) -> &'static str {
        self.lang.t(
            "Эта комбинация уже назначена другому действию.",
            "This shortcut is already in use.",
        )
    }

    fn displayed_bindings(&self) -> Bindings {
        let mut keys = Bindings::read(self.profile.library.settings());
        if let Some(fields) = self.staged_meeting_keys() {
            for (index, name) in MEETING_KEYS.iter().enumerate() {
                if let Some(value) = fields[name].as_str() {
                    keys.meeting[index] = value.to_owned();
                }
            }
        }
        keys
    }

    fn save_binding(&mut self, mode: Editing, value: String, cx: &mut Context<Self>) {
        if let Editing::Meeting(index) = mode {
            let mut keys = self.displayed_bindings();
            keys.meeting[index] = value;
            let mut patch = self.profile.library.settings()["meetingKeys"].clone();
            for (name, value) in MEETING_KEYS.into_iter().zip(&keys.meeting) {
                if patch[name].as_str().unwrap_or_default() != value {
                    patch[name] = value.clone().into();
                }
            }
            self.stage_meeting_keys(patch, cx);
            return;
        }
        let mut keys = Bindings::read(self.profile.library.settings());
        if mode == Editing::Hold {
            keys.hold = value;
        } else {
            keys.hands_free = value;
        }
        if keys.conflict() {
            self.error = Some(self.shortcut_error().into());
            cx.notify();
            return;
        }
        self.save_setting(
            json!({"hotkey":keys.hold,"handsFreeHotkey":keys.hands_free}),
            cx,
        );
    }

    // Meeting shortcuts belong to the settings draft. Register them only on
    // Save and restore the old registration if writing preferences fails.
    pub(crate) fn commit_provider_patch(&mut self, patch: Value) -> anyhow::Result<()> {
        if patch.get("meetingKeys").is_none() {
            self.profile.library.update_settings(patch)?;
            return Ok(());
        }
        let previous = self.effective_bindings();
        let next = self.displayed_bindings();
        anyhow::ensure!(!next.conflict(), "{}", self.shortcut_error());
        self.dictation.meetings.configure(
            previous.enabled,
            next.meeting.each_ref().map(String::as_str),
        )?;
        if let Err(error) = self.profile.library.update_settings(patch) {
            self.dictation.active = None;
            self.dictation.meetings.configure(
                previous.enabled,
                previous.meeting.each_ref().map(String::as_str),
            )?;
            return Err(error.into());
        }
        Ok(())
    }

    pub(crate) fn dictation_key(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editing) = self.dictation.editing else {
            return false;
        };
        let key = &event.keystroke;
        if key.key == "tab" {
            self.end_key_capture(cx);
            return false;
        }
        cx.stop_propagation();
        if event.is_held {
            return true;
        }
        if key.key == "escape" {
            self.end_key_capture(cx);
            return true;
        }
        if self.dictation.native_capture {
            return true;
        }
        if matches!(editing, Editing::Meeting(_))
            && matches!(key.key.as_str(), "delete" | "backspace")
        {
            self.complete_capture(Some(String::new()), cx);
            return true;
        }
        let m = key.modifiers;
        let mask = u8::from(m.alt)
            + 2 * u8::from(m.control)
            + 4 * u8::from(m.platform)
            + 8 * u8::from(m.shift)
            + 16 * u8::from(m.function);
        let Some(code) = physical(&key.key) else {
            return true;
        };
        let result = if matches!(editing, Editing::Meeting(_)) {
            PLATFORM.meeting_key(&code, mask)
        } else {
            PLATFORM.from_key(&code, mask)
        };
        if result.is_some() {
            self.complete_capture(result, cx);
        } else {
            self.error = Some(
                self.lang
                    .t(
                        "Используйте букву или цифру с модификатором.",
                        "Use a letter or number with a modifier.",
                    )
                    .into(),
            );
            cx.notify();
        }
        true
    }

    pub(crate) fn dictation_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let active = self.is_dictating();
        let label = if active {
            self.lang.t("Завершить диктовку", "Finish dictation")
        } else {
            self.lang.t("Диктовать", "Dictate")
        };
        let glyph = if active {
            include_bytes!("../../art/Square.svg").as_slice()
        } else {
            include_bytes!("../../art/Mic.svg").as_slice()
        };
        let compact = self.main_width() < px(if active { 620. } else { 500. });
        self.palette
            .secondary_button("dictate", label)
            .h(px(32.))
            .when(compact, |button| {
                button
                    .w(px(32.))
                    .tooltip(crate::appearance::hint(label, self.palette))
            })
            .when(!compact, |button| button.px(px(10.)).whitespace_nowrap())
            .child(icon(glyph, 16.).text_color(if active {
                rgb(0xf45761).into()
            } else {
                self.palette.ink
            }))
            .when(!compact, |button| button.child(label))
            .on_click(cx.listener(|app, _, _, cx| {
                if app.is_dictating() {
                    app.stop_dictation();
                } else {
                    app.start_trial_dictation(cx);
                }
                cx.notify();
            }))
    }

    fn binding(
        &self,
        index: usize,
        mode: Editing,
        label: &'static str,
        value: &str,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let editing = self.dictation.editing == Some(mode);
        let display = if editing {
            l.t("Нажмите сочетание", "Press shortcut").to_owned()
        } else if value.is_empty() {
            l.t("Назначить", "Set shortcut").to_owned()
        } else {
            PLATFORM.label(value, l.t("Пробел", "Space"))
        };
        let meeting = matches!(mode, Editing::Meeting(_));
        let initial = match mode {
            Editing::Hold => PLATFORM.default_hold(),
            Editing::HandsFree => PLATFORM.default_hands_free(),
            Editing::Meeting(_) => "",
        };
        let reset = if meeting {
            l.t("Снять сочетание", "Remove shortcut")
        } else {
            l.t("Сбросить сочетание", "Reset shortcut")
        };
        let glyph = if meeting {
            include_bytes!("../../art/X.svg").as_slice()
        } else {
            include_bytes!("../../art/RotateCcw.svg").as_slice()
        };
        let disabled = self.shortcuts_reserved() || self.access_disabled();
        let key = self
            .setting_field(
                p.control(("shortcut", index), label)
                    .aria_value(display.clone())
                    .aria_toggled(editing.into())
                    .h(px(ACTION_HEIGHT))
                    .min_w(px(118.))
                    .max_w(px(238.))
                    .px(px(10.))
                    .rounded(px(9.))
                    .child(div().min_w_0().truncate().child(display)),
            )
            .when(!editing, |el| el.hover(|s| s.bg(p.field_hover())))
            .when(editing, |el| {
                el.text_color(p.bg)
                    .bg(p.ink)
                    .hover(|s| s.bg(p.ink))
                    .on_mouse_down_out(cx.listener(move |app, _, _, cx| {
                        if app.dictation.editing == Some(mode) {
                            app.end_key_capture(cx);
                        }
                    }))
            })
            .when(disabled, |el| {
                el.opacity(0.5).tab_stop(false).cursor_default()
            })
            .when(!disabled, |el| {
                el.on_click(cx.listener(move |app, _, win, cx| {
                    if editing {
                        app.end_key_capture(cx);
                    } else {
                        app.begin_key_capture(mode, win, cx);
                    }
                }))
            });
        let reset_name = if meeting {
            format!("{reset} · {label}")
        } else {
            format!(
                "{} {}",
                l.t("Вернуть", "Restore"),
                PLATFORM.label(initial, l.t("Пробел", "Space"))
            )
        };
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .child(key)
            .when(value != initial, |row| {
                row.child(
                    p.button(("reset-shortcut", index), reset_name.clone())
                        .tooltip(crate::appearance::hint(reset_name, p))
                        .size(px(ACTION_HEIGHT))
                        .child(icon(glyph, 15.).text_color(p.muted))
                        .when(disabled || editing, |d| {
                            d.opacity(0.5).tab_stop(false).cursor_default()
                        })
                        .when(!disabled && !editing, |d| {
                            d.on_click(cx.listener(move |app, _, _, cx| {
                                app.end_key_capture(cx);
                                app.save_binding(mode, initial.into(), cx);
                            }))
                        }),
                )
            });
        let name = [
            "hold-keys",
            "free-keys",
            "start-keys",
            "pause-keys",
            "stop-keys",
        ][index];
        let caption = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(110.))
            .gap(px(2.))
            .child(label)
            .when(mode == Editing::HandsFree, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.muted)
                        .child(l.t("Нажать ещё раз — остановить", "Press again to stop")),
                )
            });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(16.))
            .min_h(px(ACTION_HEIGHT))
            .items_center()
            .justify_between()
            .child(caption)
            .child(self.appearance.observe(name, buttons))
    }

    fn key_rows(&self, group: Div, bindings: &Bindings, cx: &Context<Self>) -> Div {
        let l = self.lang;
        group
            .child(self.binding(
                0,
                Editing::Hold,
                l.t("Диктовка с удержанием", "Hold to dictate"),
                &bindings.hold,
                cx,
            ))
            .child(self.binding(
                1,
                Editing::HandsFree,
                l.t("Диктовка без рук", "Hands-free dictation"),
                &bindings.hands_free,
                cx,
            ))
    }

    #[cfg(target_os = "macos")]
    fn fn_advice(&self, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let label = l.t("Клавиатура", "Keyboard");
        let text = l.t(
            "В настройках клавиатуры для Fn или клавиши глобуса выберите «Действие не требуется».",
            "In Keyboard settings, set the Fn or Globe key action to “Do Nothing”.",
        );
        let disabled = self.access_disabled();
        let action = self
            .setting_field(
                p.setting_button("fn-keyboard", label)
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .px(px(10.))
                    .child(icon(include_bytes!("../setup/access/Keyboard.svg"), 15.))
                    .child(label),
            )
            .when(disabled, |d| {
                d.tab_stop(false).cursor_default().opacity(0.5)
            })
            .when(!disabled, |d| {
                d.on_click(cx.listener(|_, _, _, cx| {
                    if !cfg!(test) {
                        cx.open_url(
                            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
                        );
                    }
                }))
            });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(p.muted)
                    .child(text),
            )
            .child(action)
    }

    pub(crate) fn dictation_bindings(&self, cx: &Context<Self>) -> Div {
        if self.shortcuts_reserved() {
            return div();
        }
        let bindings = Bindings::read(self.profile.library.settings());
        let title = self.lang.t("Клавиши диктовки", "Dictation shortcuts");
        let body = self.settings_section(title, None).child(self.key_rows(
            self.display_group(),
            &bindings,
            cx,
        ));
        #[cfg(target_os = "macos")]
        let body = body.child(self.fn_advice(cx));
        body
    }

    pub(crate) fn dictation_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let bindings = self.displayed_bindings();
        let listen = bindings.listen;
        let heading = l.t("Диктовка", "Dictation");
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(GROUP_GAP))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(l.t("Диктовка в любом приложении", "Dictation in any app")),
            )
            .child(
                self.switch_control("listen", heading, listen)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.end_key_capture(cx);
                        let mut current = Bindings::read(app.profile.library.settings());
                        current.listen = !listen;
                        if current.conflict() {
                            app.error = Some(app.shortcut_error().into());
                            cx.notify();
                        } else {
                            app.save_setting(json!({"listen":!listen}), cx)
                        }
                    })),
            );
        let body = settings_stack().child(
            self.settings_section(heading, None).child(
                self.display_group()
                    .child(self.appearance.observe("listen-switch", row)),
            ),
        );
        if !listen && !bindings.enabled {
            return body;
        }
        let mut group = self.display_group();
        if listen {
            group = self.key_rows(group, &bindings, cx);
        }
        if bindings.enabled {
            for (i, label) in [
                l.t("Начать запись встречи", "Start meeting recording"),
                l.t("Пауза и продолжение встречи", "Pause or resume meeting"),
                l.t("Завершить и сохранить встречу", "Stop and save meeting"),
            ]
            .into_iter()
            .enumerate()
            {
                group = group.child(self.binding(
                    2 + i,
                    Editing::Meeting(i),
                    label,
                    &bindings.meeting[i],
                    cx,
                ));
            }
        }
        let shortcuts = self
            .settings_section(
                l.t("Горячие клавиши", "Keyboard shortcuts"),
                Some(l.t(
                    "Сочетания работают и в других приложениях.",
                    "These shortcuts also work in other apps.",
                )),
            )
            .child(group);
        #[cfg(target_os = "macos")]
        let shortcuts = shortcuts.when(listen, |d| d.child(self.fn_advice(cx)));
        body.child(shortcuts)
    }
}

impl Bindings {
    fn conflict(&self) -> bool {
        let meeting = self.meeting.each_ref().map(String::as_str);
        if self.listen {
            collide(&self.hold, &self.hands_free, &meeting)
        } else {
            collide(&self.hold, &self.hands_free, &[]) || collide("", "", &meeting)
        }
    }
}

fn physical(key: &str) -> Option<String> {
    if matches!(key.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z']) {
        return Some(format!("Key{}", key.to_ascii_uppercase()));
    }
    if matches!(key.as_bytes(), [b'0'..=b'9']) {
        return Some(format!("Digit{key}"));
    }
    if key.starts_with('f') && key[1..].parse::<u8>().is_ok() {
        return Some(key.to_ascii_uppercase());
    }
    Some(
        match key {
            "space" => "Space",
            "enter" => "Enter",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            "insert" => "Insert",
            "down" => "ArrowDown",
            "up" => "ArrowUp",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            "fn" => "Fn",
            "-" => "Minus",
            "=" => "Equal",
            "," => "Comma",
            "." => "Period",
            "/" => "Slash",
            ";" => "Semicolon",
            "[" => "BracketLeft",
            "]" => "BracketRight",
            "\\" => "Backslash",
            "'" => "Quote",
            "`" => "Backquote",
            _ => return None,
        }
        .into(),
    )
}
