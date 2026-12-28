use super::{Backend, Controller, Language, State, Status, system_pane};
use std::{
    cell::{Cell, RefCell},
    io,
};

struct Fake {
    reads: Cell<usize>,
    writes: RefCell<Vec<bool>>,
    observed: Cell<Option<Status>>,
    accepted: Cell<Status>,
    ignore: Cell<bool>,
    refuse: Cell<bool>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            reads: Cell::new(0),
            writes: RefCell::new(vec![]),
            observed: Cell::new(Some(Status::Disabled)),
            accepted: Cell::new(Status::Enabled),
            ignore: Cell::new(false),
            refuse: Cell::new(false),
        }
    }
}

impl Backend for Fake {
    fn status(&self) -> io::Result<Status> {
        self.reads.set(self.reads.get() + 1);
        self.observed
            .get()
            .ok_or_else(|| io::Error::other("read failed"))
    }
    fn change(&self, enable: bool) -> io::Result<()> {
        self.writes.borrow_mut().push(enable);
        if self.refuse.get() {
            return Err(io::Error::other("write failed"));
        }
        if !self.ignore.get() {
            self.observed.set(Some(if enable {
                self.accepted.get()
            } else {
                Status::Disabled
            }));
        }
        Ok(())
    }
}

#[test]
fn development_and_isolated_profiles_never_access_the_os() {
    for (isolated, installed, supported, state) in [
        (true, true, true, State::Isolated),
        (true, false, true, State::Isolated),
        (false, false, true, State::Development),
        (false, true, false, State::Unsupported),
    ] {
        let mut c = Controller::new(Fake::default(), isolated, installed, supported);
        c.refresh();
        assert_eq!(c.state, state);
        assert!(c.set(true, Language::En).is_err());
        assert!(c.reset(Language::En).is_ok());
        assert_eq!(c.backend.reads.get(), 0);
        assert!(c.backend.writes.borrow().is_empty());
    }
}

#[test]
fn reads_never_restore_revoked_consent() -> anyhow::Result<()> {
    for expected in [Status::Enabled, Status::Blocked, Status::RequiresApproval] {
        let mut c = Controller::new(Fake::default(), false, true, true);
        c.backend.accepted.set(expected);
        c.set(true, Language::Ru)?;
        assert_eq!(c.state, State::Item(expected));
        assert!(c.state.registered());
        assert_eq!(c.state.needs_settings(), expected != Status::Enabled);
        c.backend.observed.set(Some(Status::Disabled));
        c.refresh();
        assert!(!c.state.registered());
        assert_eq!(&*c.backend.writes.borrow(), &[true]);
        c.backend.observed.set(Some(expected));
        c.reset(Language::En)?;
        assert_eq!(c.state, State::Item(Status::Disabled));
        assert_eq!(&*c.backend.writes.borrow(), &[true, false]);
    }
    Ok(())
}

#[test]
fn failures_and_silent_rejection_are_not_success() {
    let mut c = Controller::new(Fake::default(), false, true, true);
    c.backend.ignore.set(true);
    assert!(c.set(true, Language::Ru).is_err());
    c.backend.observed.set(Some(Status::Enabled));
    assert!(c.reset(Language::En).is_err());
    c.backend.observed.set(None);
    c.refresh();
    assert_eq!(c.state, State::Error);
    assert!(c.set(true, Language::En).is_err());
    c.backend.refuse.set(true);
    assert!(c.set(false, Language::En).is_err());
    assert_eq!(c.state, State::Error);
    if cfg!(windows) {
        assert_eq!(system_pane(), Some("ms-settings:startupapps"));
    }
    if cfg!(target_os = "macos") {
        assert_eq!(
            system_pane(),
            Some("x-apple.systempreferences:com.apple.LoginItems-Settings.extension")
        );
    }
}

#[cfg(any(
    windows,
    all(target_os = "macos", feature = "gpu-probe", feature = "test-channel")
))]
pub(crate) fn exercise(
    root: &gpui::Entity<crate::Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};
    use gpui::px;
    ensure!(root.read(cx).startup.controller.state == State::Isolated);
    let initial = root.read(cx).profile.library.settings()["quitToTray"].clone();
    let before = root.read(cx).profile.library.settings()["startup"].clone();
    for lang in [Language::Ru, Language::En] {
        for theme in ["light", "dark"] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                app.page = crate::Page::Settings;
                app.settings_tab = crate::settings::Tab::System;
                app.save_setting(serde_json::json!({"theme":theme}), cx);
                app.focus.focus(win, cx);
            });
            win.draw(cx).clear(cx);
            let observed = &root.read(cx).appearance;
            let card = observed
                .observed_bounds("startup-section", 1)
                .context("missing startup card")?;
            let select = observed
                .observed_bounds("startup-close", 1)
                .context("missing close picker")?;
            let toggle = observed
                .observed_bounds("startup-launch", 1)
                .context("missing login switch")?;
            let track_bottom = toggle.center().y + px(crate::settings::SWITCH_HEIGHT / 2.);
            for inset in [
                select.top() - card.top(),
                card.right() - select.right(),
                card.right() - toggle.right(),
                card.bottom() - track_bottom,
            ] {
                ensure!(
                    (inset - px(crate::settings::GROUP_GAP)).abs() <= px(1.),
                    "Unequal app behavior insets: {card:?}, {select:?}, {toggle:?}, {inset:?}"
                );
            }
            for id in ["startup-close", "startup-notifications", "startup-launch"] {
                let left = observed
                    .observed_bounds(id, 0)
                    .context("missing startup label")?;
                let right = observed
                    .observed_bounds(id, 1)
                    .context("missing startup control")?;
                ensure!(
                    left.right() <= right.left()
                        && right.right() <= win.viewport_size().width
                        && (right.size.height - px(34.)).abs() <= px(1.),
                    "overlap in {id}: {left:?} / {right:?}"
                );
            }
        }
    }
    root.update(cx, |app, cx| -> anyhow::Result<()> {
        app.change_startup(true, win, cx);
        ensure!(
            app.error.take().is_some(),
            "isolated startup was not rejected"
        );
        app.startup.reset(app.lang)?;
        ensure!(app.startup.controller.state == State::Isolated);
        ensure!(
            app.profile.library.settings()["quitToTray"] == initial
                && app.profile.library.settings()["startup"] == before
        );
        Ok(())
    })
}

#[cfg(all(target_os = "macos", feature = "gpu-probe", feature = "test-channel"))]
#[gpui::test]
fn command_q_saves_the_focused_note_before_debounce(cx: &mut gpui::TestAppContext) {
    use crate::{Phase, Profile, Resona, detail::Tab};
    use gpui::{AnyWindowHandle, EntityInputHandler, Keystroke, px, size};
    let temp = tempfile::tempdir().unwrap();
    let mut profile =
        Profile::load_with_args([format!("--user-data-dir={}", temp.path().display())]).unwrap();
    profile.phase = Phase::Library;
    profile
        .library
        .update_settings(serde_json::json!({
            "quitToTray": false, "listen": false, "cliEnabled": false, "autoSync": false
        }))
        .unwrap();
    let mut note = resona_library::Entry::new("note", "Draft");
    note.status = "ready".into();
    let id = note.id.clone();
    profile.library.put(note).unwrap();
    cx.update(crate::editor::init);
    let handle = cx.open_window(size(px(800.), px(600.)), |win, cx| {
        let mut app = Resona::new(profile, win, cx);
        app.current = Some(id.clone());
        app.tab = Tab::Note;
        app
    });
    let window: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        crate::tray::mac::bind(window, cx);
        handle
            .update(cx, |app, win, cx| {
                app.edit_note(win, cx);
                app.editing.as_ref().unwrap().update(cx, |field, cx| {
                    field.replace_text_in_range(None, "Last edit", win, cx)
                });
            })
            .unwrap();
    });
    for key in ["ctrl-q", "cmd-shift-q", "cmd-q"] {
        cx.update(|cx| {
            assert!(handle.read(cx).unwrap().pending_note.is_some());
            window
                .update(cx, |_, win, cx| {
                    win.draw(cx).clear(cx);
                    win.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
        });
    }
    cx.update(|cx| {
        let app = handle.read(cx).unwrap();
        assert!(app.pending_note.is_none());
        assert_eq!(app.profile.library.get(&id).unwrap().notes, "Last edit");
        let focus = app.focus.clone();
        window
            .update(cx, |_, win, cx| {
                win.focus(&focus, cx);
                win.draw(cx).clear(cx);
                assert!(win.dispatch_keystroke(Keystroke::parse("cmd-й").unwrap(), cx));
            })
            .unwrap();
    });
}

#[cfg(all(target_os = "macos", feature = "gpu-probe", feature = "test-channel"))]
#[gpui::test]
fn startup_card_insets(cx: &mut gpui::TestAppContext) {
    use crate::{Phase, Profile, Resona};
    let temp = tempfile::tempdir().unwrap();
    let mut profile =
        Profile::load_with_args([format!("--user-data-dir={}", temp.path().display())]).unwrap();
    profile
        .library
        .update_settings(serde_json::json!({"listen":false,"onboarded":true,"modelsReviewed":true}))
        .unwrap();
    cx.update(crate::editor::init);
    let handle = cx.open_window(gpui::size(gpui::px(560.), gpui::px(410.)), |win, cx| {
        let mut app = Resona::new(profile, win, cx);
        app.phase = Phase::Library;
        app
    });
    let entity = cx.read(|cx| handle.entity(cx)).unwrap();
    let window: gpui::AnyWindowHandle = handle.into();
    for width in [560., 1030.] {
        cx.simulate_window_resize(window, gpui::size(gpui::px(width), gpui::px(410.)));
        cx.update(|cx| window.update(cx, |_, win, cx| exercise(&entity, win, cx)))
            .unwrap()
            .unwrap();
    }
}
