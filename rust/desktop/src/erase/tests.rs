use super::{Action, Selection, phrase};
use crate::{Language, Profile};
use anyhow::Result;
use serde_json::json;

#[test]
fn confirmation_is_literal_localized_and_bound_to_one_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut profile =
        Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())])?;
    for (lang, expected, wrong) in [
        (Language::Ru, "Стереть мои данные", Language::En),
        (Language::En, "Erase my data", Language::Ru),
    ] {
        let selected = Selection::new(&profile, Action::All, lang);
        assert!(selected.matches(&profile, lang, expected));
        assert!(!selected.matches(&profile, wrong, phrase(wrong)));
        for value in [
            "",
            phrase(wrong),
            &expected.to_lowercase(),
            &format!(" {expected}"),
            &format!("{expected}\n"),
        ] {
            assert!(!selected.matches(&profile, lang, value));
        }
        profile
            .library
            .update_settings(json!({"uiLanguage":lang.code()}))?;
        assert!(!selected.matches(&profile, lang, expected));
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn exercise(
    root: &gpui::Entity<crate::Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Result<()> {
    use crate::{Page, settings::Tab};
    use anyhow::{Context as _, ensure};
    use gpui::{
        Focusable, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px,
    };
    let original = root.read(cx).profile.library.entries().len();
    for lang in [Language::En, Language::Ru] {
        for theme in ["light", "dark"] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                app.page = Page::Settings;
                app.settings_tab = Tab::Data;
                app.save_setting(json!({"theme":theme}), cx);
                app.models
                    .fixture_installed(resona_audio::speech::ModelId::Gigaam4);
                app.focus.focus(win, cx);
            });
            win.draw(cx).clear(cx);
            for action in [Action::Models, Action::All] {
                root.update(cx, |app, cx| app.ask_cleanup(action, win, cx));
                win.draw(cx).clear(cx);
                let app = root.read(cx);
                let dialog = app.erase.dialog.as_ref().context("missing confirmation")?;
                let input = dialog.input.clone();
                for id in [
                    "remove-models",
                    "remove-application",
                    "erase-data",
                    "erase-actions",
                ] {
                    let left = app
                        .appearance
                        .observed_bounds(id, 0)
                        .context("missing label")?;
                    let right = app
                        .appearance
                        .observed_bounds(id, 1)
                        .context("missing control")?;
                    ensure!(
                        left.right() <= right.left()
                            && right.right() <= win.viewport_size().width
                            && (right.size.height - px(34.)).abs() <= px(1.),
                        "{id}: {left:?} {right:?}"
                    );
                    if id == "erase-actions" {
                        ensure!(
                            (left.size.height - right.size.height).abs() <= px(1.)
                                && right.bottom() <= win.viewport_size().height
                        );
                    }
                }
                if action == Action::All {
                    ensure!(input.focus_handle(cx).is_focused(win));
                    ensure!(input.read(cx).value().is_empty() && !app.confirmed_cleanup(cx));
                    input.update(cx, |editor, cx| {
                        editor.set_value(phrase(lang).to_owned(), cx)
                    });
                    win.draw(cx).clear(cx);
                    ensure!(root.read(cx).confirmed_cleanup(cx));
                    win.dispatch_keystroke(Keystroke::parse("enter")?, cx);
                    ensure!(root.read(cx).erase.open() && !root.read(cx).erase.busy());
                    for _ in 0..3 {
                        ensure!(win.dispatch_keystroke(Keystroke::parse("tab")?, cx));
                        win.draw(cx).clear(cx);
                    }
                    ensure!(input.focus_handle(cx).is_focused(win), "Tab escaped modal");
                    root.update(cx, |app, cx| {
                        app.erase.active = true;
                        app.erase.dialog.as_ref().unwrap().focus.focus(win, cx);
                        cx.notify();
                    });
                    win.draw(cx).clear(cx);
                    for key in ["escape", "tab", "ctrl-k"] {
                        ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
                    }
                    for position in [
                        point(px(7.), px(7.)),
                        root.read(cx)
                            .appearance
                            .observed_bounds("erase-actions", 0)
                            .unwrap()
                            .center(),
                    ] {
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
                    }
                    let app = root.read(cx);
                    ensure!(
                        app.erase.open()
                            && app.erase.busy()
                            && !app.search_open
                            && app.settings_tab == Tab::Data,
                        "interaction leaked through active modal"
                    );
                    root.update(cx, |app, cx| {
                        app.erase.active = false;
                        cx.notify();
                    });
                    win.draw(cx).clear(cx);
                    input.focus_handle(cx).focus(win, cx);
                    win.draw(cx).clear(cx);
                }
                ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
                win.draw(cx).clear(cx);
                ensure!(!root.read(cx).erase.open(), "Escape left {action:?} open");
                ensure!(root.read(cx).profile.library.entries().len() == original);
            }
        }
    }
    Ok(())
}
