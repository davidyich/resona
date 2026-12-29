#[cfg(any(windows, all(target_os = "macos", feature = "gpu-probe")))]
use super::*;

#[cfg(any(windows, all(target_os = "macos", feature = "gpu-probe")))]
impl Appearance {
    pub(crate) fn observed_bounds(&self, id: &'static str, index: usize) -> Option<Bounds<Pixels>> {
        self.rows.borrow().get(id)?.get(index).copied()
    }

    #[cfg(windows)]
    pub(crate) fn check_controls(
        &self,
        id: &'static str,
        window: &Window,
        height: f32,
        minimum: usize,
    ) -> anyhow::Result<()> {
        let rows = self.rows.borrow();
        let Some(row) = rows.get(id) else {
            anyhow::bail!("missing layout for {id}")
        };
        let controls = row
            .iter()
            .filter(|b| b.size.height > px(0.) && b.size.width > px(0.))
            .collect::<Vec<_>>();
        anyhow::ensure!(
            controls.len() >= minimum
                && controls.iter().all(|b| b.left() >= px(0.)
                    && b.right() <= window.viewport_size().width
                    && (b.size.height - px(height)).abs() <= px(1.))
                && controls
                    .windows(2)
                    .all(|p| p[0].right() <= p[1].left()
                        && (p[0].top() - p[1].top()).abs() <= px(1.)),
            "misaligned {id}: {controls:?}"
        );
        Ok(())
    }

    #[cfg(any(windows, feature = "test-channel"))]
    pub(crate) fn exercise_language_picker(
        root: &Entity<Resona>,
        menu: Picker,
        win: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        use anyhow::{Context as _, ensure};
        let trigger = root.read(cx).appearance.picker_focus[menu as usize]
            .get()
            .context("missing language picker")?[0]
            .clone();
        trigger.focus(win, cx);
        win.draw(cx).clear(cx);
        for (key, expected) in [("end", Language::Zh), ("home", Language::Ru)] {
            for key in ["down", key, "enter"] {
                ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
                win.draw(cx).clear(cx);
            }
            ensure!(root.read(cx).lang == expected && trigger.is_focused(win));
        }
        Ok(())
    }
}

/// Called by the hidden first-run probe after the installation is complete.
/// This uses real GPUI layout boxes at the smallest supported window size.
#[cfg(windows)]
pub(crate) fn exercise(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    use crate::{Page, settings::Tab};
    use anyhow::ensure;
    let before = root.read(cx).profile.library.settings()["language"].clone();
    let rows = root.read(cx).appearance.rows.clone();
    let original = root.read(cx).lang;
    for lang in Language::ALL
        .into_iter()
        .filter(|l| *l != original)
        .chain([original])
    {
        for theme in ["light", "dark"] {
            rows.borrow_mut().clear();
            root.update(cx, |app, cx| {
                app.page = Page::Settings;
                app.settings_tab = Tab::Appearance;
                app.set_choice(Picker::Language, lang.code(), cx);
                app.set_choice(Picker::Theme, theme, cx);
                app.focus.focus(win, cx);
                cx.notify();
            });
            win.draw(cx).clear(cx);
            let area = win.viewport_size().width;
            {
                let rows = rows.borrow();
                for id in ["language", "theme", "accent", "glass"] {
                    let Some(pair) = rows.get(id) else {
                        anyhow::bail!("missing layout for {id}")
                    };
                    ensure!(
                        pair.len() == 2
                            && pair[0].right() <= pair[1].left()
                            && pair[1].right() <= area,
                        "overlap in {id}: {pair:?}"
                    );
                    ensure!(
                        (pair[1].size.height - px(34.)).abs() <= px(1.),
                        "control height in {id}: {pair:?}"
                    );
                }
            }
            ensure!(
                root.read(cx).lang == lang
                    && root.read(cx).profile.library.settings()["uiLanguage"] == lang.code()
                    && root.read(cx).profile.library.settings()["language"] == before
            );
            if lang == Language::Ru && theme == "light" {
                Appearance::exercise_language_picker(root, Picker::Language, win, cx)?;
            }
            let position = rows.borrow()["theme"][1].center();
            ensure!(
                position.y > px(0.) && position.y < win.viewport_size().height,
                "offscreen theme picker at {position:?}"
            );
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.draw(cx).clear(cx);
            ensure!(
                root.read(cx).appearance.menu == Some(Picker::Theme),
                "theme picker did not open"
            );
            ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
            ensure!(root.read(cx).appearance.menu.is_none());
            for color in &ACCENTS {
                root.update(cx, |app, cx| {
                    app.save_setting(json!({"accent":color.id}), cx)
                });
                win.draw(cx).clear(cx);
                let expected = Hsla::from(rgb(if theme == "dark" {
                    color.dark
                } else {
                    color.light
                }));
                ensure!(
                    root.read(cx).palette.accent == expected,
                    "palette did not follow {} {theme}",
                    color.id
                );
            }
            rows.borrow_mut().clear();
            root.update(cx, |app, cx| {
                app.settings_tab = Tab::Features;
                app.appearance
                    .only_recordings(app.profile.library.settings());
                cx.notify();
            });
            win.draw(cx).clear(cx);
            let entries = rows.borrow();
            for id in [
                "meetingsEnabled",
                "voiceNotesEnabled",
                "all",
                "dictation",
                "calendar",
                "tasks",
                "objects",
                "vocabulary",
                "settings-actions",
            ] {
                let Some(row) = entries.get(id) else {
                    anyhow::bail!("missing section {id}")
                };
                ensure!(
                    row.len() >= 2
                        && row.last().unwrap().right() <= area
                        && row.windows(2).all(|pair| pair[0].right() <= pair[1].left()),
                    "section overflow in {id}: {row:?}"
                );
                ensure!(
                    (row.last().unwrap().size.height - px(34.)).abs() <= px(1.),
                    "switch height in {id}"
                );
            }
            drop(entries);
            ensure!(root.read(cx).appearance.dirty() && root.read(cx).visible_pages().len() > 1);
            root.update(cx, |app, cx| {
                app.appearance.reset();
                cx.notify();
            });
        }
    }
    let snapshot = root.read(cx).profile.library.settings().clone();
    let previous = root.read(cx).profile.library.revision();
    root.update(cx, |app, cx| {
        app.appearance.only_recordings(&snapshot);
        app.stage_voice_mic("fixture-offline-mic", cx);
        app.stage_meeting_keys(serde_json::json!({"start":"","pause":"","stop":""}), cx);
    });
    win.draw(cx).clear(cx);
    let position = rows.borrow()["settings-actions"][1].center();
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).visible_pages() == [Page::Library]
            && !root.read(cx).settings_changed(cx)
            && root.read(cx).profile.library.settings()["micId"] == "fixture-offline-mic"
            && root.read(cx).profile.library.revision() == previous + 1,
        "combined settings save failed: {:?}",
        root.read(cx).error
    );
    root.update(cx, |app, cx| {
        app.stage_voice_mic(snapshot["micId"].as_str().unwrap_or_default(), cx);
        let prefs = app.profile.library.settings();
        for key in [
            "showDictations",
            "showCalendar",
            "showObjects",
            "showTasks",
            "showVocabulary",
        ] {
            app.appearance.stage(
                prefs,
                key,
                Value::Bool(snapshot[key].as_bool().unwrap_or(key != "showObjects")),
            );
        }
        app.save_provider(cx);
        app.save_setting(json!({"accent":"blue"}), cx);
    });
    win.draw(cx).clear(cx);
    let active = rows.borrow()["all"][0].center();
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: point(px(180.), px(240.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(194.) - active.y)),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    let from = rows.borrow()["dictation"][0].center();
    let to = rows.borrow()["all"][1].center();
    ensure!(
        from.y < win.viewport_size().height && to.y > px(90.),
        "scroll to [{from:?}, {to:?}] failed"
    );
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position: from,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    for position in [from + point(px(8.), px(0.)), to] {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
    }
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position: to,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).appearance.dirty() && root.read(cx).visible_pages()[0] == Page::Library,
        "section drag {from:?} → {to:?} did not create an isolated draft"
    );
    root.update(cx, |app, cx| {
        app.save_provider(cx);
        app.settings_tab = Tab::System;
        app.page = Page::Library;
    });
    ensure!(root.read(cx).visible_pages()[..2] == [Page::Dictations, Page::Library]);
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "gpu-probe", feature = "test-channel"))]
mod clicks {
    use super::{Page, Picker, Profile, Resona, json};
    use gpui::{
        AnyWindowHandle, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
        TestAppContext, px, size,
    };
    #[gpui::test]
    fn settings_picker_second_click_closes_without_changing_the_value(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let mut profile =
            Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())]).unwrap();
        profile
            .library
            .update_settings(
                json!({"onboarded":true, "modelsReviewed":true, "listen":false, "autoSync":false}),
            )
            .unwrap();
        cx.update(crate::editor::init);
        let handle = cx.open_window(size(px(1030.), px(748.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = crate::Phase::Library;
            app.page = Page::Settings;
            app.settings_tab = crate::settings::Tab::Appearance;
            app
        });
        let entity = cx.read(|cx| handle.entity(cx)).unwrap();
        let window: AnyWindowHandle = handle.into();
        cx.update(|cx| {
            window.update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let before = entity.read(cx).profile.library.settings()["theme"].clone();
                let position = entity
                    .read(cx)
                    .appearance
                    .observed_bounds("theme", 1)
                    .unwrap()
                    .center();
                for open in [true, false, true] {
                    win.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button: MouseButton::Left,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    // Repaint between press and release like a real trackpad click.
                    win.draw(cx).clear(cx);
                    win.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position,
                            button: MouseButton::Left,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                    assert!(
                        entity.read(cx).appearance.menu == open.then_some(Picker::Theme),
                        "expected open={open}"
                    );
                }
                assert!(win.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx));
                let app = entity.read(cx);
                assert!(app.appearance.menu.is_none());
                assert_eq!(app.profile.library.settings()["theme"], before);
                win.remove_window();
            })
        })
        .unwrap();
    }
}

#[cfg(feature = "gpu-probe")]
mod switches {
    use crate::{Phase, Profile, Resona, settings::Tab};
    use gpui::{
        AnyWindowHandle, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent,
        PlatformInput, ScrollDelta, ScrollEvent, VisualTestContext, point, px, size,
    };
    use serde_json::json;

    #[gpui::test]
    fn settings_switch_pointer_and_keyboard_change_only_glass(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_with_args([
            format!("--user-data-dir={}", temp.path().display()),
            "--lang=en".into(),
        ])
        .unwrap();
        profile.library.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoSync":false,"theme":"dark","glass":true,"accent":"blue","uiLanguage":"en"})).unwrap();
        cx.update(crate::editor::init);
        let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app.open_settings(Tab::Appearance, cx);
            app
        });
        let entity = cx.read(|cx| handle.entity(cx)).unwrap();
        let window: AnyWindowHandle = handle.into();
        VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
        cx.update(|cx| {
            window
                .update(cx, |_, win, cx| {
                    let press = |key: &str, win: &mut gpui::Window, cx: &mut gpui::App| {
                        let keystroke =
                            Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
                        win.dispatch_keystroke(keystroke.clone(), cx);
                        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
                        win.draw(cx).clear(cx);
                    };
                    let click = |position, win: &mut gpui::Window, cx: &mut gpui::App| {
                        win.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        win.draw(cx).clear(cx);
                        win.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        win.draw(cx).clear(cx);
                    };
                    win.draw(cx).clear(cx);
                    let initial = entity.read(cx).profile.library.settings().clone();
                    let revision = entity.read(cx).profile.library.revision();
                    win.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: point(px(300.), px(240.)),
                            delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                    let rect = entity
                        .read(cx)
                        .appearance
                        .observed_bounds("glass", 1)
                        .unwrap();
                    assert!(
                        rect.top() > px(90.) && rect.bottom() <= px(380.),
                        "{rect:?}"
                    );
                    assert_eq!(rect.size, size(px(42.), px(34.)));
                    for n in 1..=2 {
                        click(rect.center(), win, cx);
                        let mut expected = initial.clone();
                        expected["glass"] = json!(n == 2);
                        assert_eq!(entity.read(cx).profile.library.settings(), &expected);
                        assert_eq!(entity.read(cx).profile.library.revision(), revision + n);
                    }
                    let mut found = false;
                    for _ in 0..64 {
                        let tree: serde_json::Value =
                            serde_json::from_str(&win.debug_a11y_tree_json().unwrap()).unwrap();
                        let id = tree["gpui_focus"].as_str().unwrap_or("");
                        if tree["nodes"][id]["aria"]["label"] == "Translucency" {
                            found = true;
                            break;
                        }
                        press("tab", win, cx);
                    }
                    assert!(found);
                    let focus = win.focused(cx).unwrap();
                    press("space", win, cx);
                    assert_eq!(entity.read(cx).profile.library.settings()["glass"], false);
                    assert!(focus.is_focused(win));
                    press("enter", win, cx);
                    assert_eq!(entity.read(cx).profile.library.settings(), &initial);
                    assert_eq!(entity.read(cx).profile.library.revision(), revision + 4);
                    entity.update(cx, |app, cx| app.open_settings(Tab::System, cx));
                    win.draw(cx).clear(cx);
                    let y = entity
                        .read(cx)
                        .appearance
                        .observed_bounds("startup-launch", 1)
                        .unwrap()
                        .center()
                        .y;
                    win.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: point(px(300.), px(240.)),
                            delta: ScrollDelta::Pixels(point(px(0.), px(260.) - y)),
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                    let unavailable = entity
                        .read(cx)
                        .appearance
                        .observed_bounds("startup-launch", 1)
                        .unwrap();
                    assert!(
                        unavailable.top() >= px(90.) && unavailable.bottom() <= px(380.),
                        "{unavailable:?}"
                    );
                    click(unavailable.center(), win, cx);
                    assert_eq!(entity.read(cx).profile.library.settings(), &initial);
                    assert_eq!(entity.read(cx).profile.library.revision(), revision + 4);
                    win.remove_window();
                })
                .unwrap()
        });
    }
}
