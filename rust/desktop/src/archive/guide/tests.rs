use super::*;
use crate::archive::controls::Setting;
use anyhow::{Result, ensure};

pub(in crate::archive) fn check_guide(
    app: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let press = |key, win: &mut Window, cx: &mut App| -> Result<()> {
        let keystroke = Keystroke::parse(key)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };
    let original = app.read(cx).lang;
    for (lang, cloud, existing) in [
        (Language::Ru, false, false),
        (Language::En, false, true),
        (Language::Ru, true, true),
        (Language::En, true, false),
    ] {
        app.update(cx, |app, cx| {
            app.lang = lang;
            app.change_archive(Setting::Cloud, cloud, cx);
            app.change_archive(Setting::Existing, existing, cx);
            app.archive.draft.token.update(cx, |field, cx| {
                field.set_value("SYNTHETIC_GUIDE_TOKEN".into(), cx);
            });
            app.archive.draft.password.update(cx, |field, cx| {
                field.set_value("SYNTHETIC_GUIDE_PASSWORD".into(), cx);
            });
            app.archive.guide.trigger.focus(win, cx);
            cx.notify();
        });
        win.draw(cx).clear(cx);
        press("enter", win, cx)?;
        #[cfg(target_os = "macos")]
        {
            let tree = win
                .debug_a11y_tree_json()
                .expect("missing accessibility tree");
            ensure!(!tree.contains("SYNTHETIC_GUIDE_TOKEN"));
            ensure!(!tree.contains("SYNTHETIC_GUIDE_PASSWORD"));
        }
        {
            let app = app.read(cx);
            let guide = &app.archive.guide;
            ensure!(app.archive_guide_open() && guide.close.is_focused(win));
            let route = guide.route.expect("open guide route");
            ensure!((route.cloud, route.existing) == (cloud, existing));
            let bounds = guide.scroll.bounds();
            let viewport = win.viewport_size();
            ensure!(bounds.size.height > px(0.) && bounds.size.width > px(0.));
            ensure!(
                bounds.left() >= px(16.)
                    && bounds.right() <= viewport.width - px(16.)
                    && bounds.top() >= px(16.)
                    && bounds.bottom() <= viewport.height - px(16.)
            );
        }
        press("tab", win, cx)?;
        let guide = &app.read(cx).archive.guide;
        if cloud && !existing {
            ensure!(guide.instructions.is_focused(win));
            press("shift-tab", win, cx)?;
            ensure!(app.read(cx).archive.guide.close.is_focused(win));
            press("end", win, cx)?;
            let scroll = &app.read(cx).archive.guide.scroll;
            ensure!(scroll.max_offset().y > px(0.) && scroll.offset().y == -scroll.max_offset().y);
            press("home", win, cx)?;
            ensure!(app.read(cx).archive.guide.scroll.offset().y == px(0.));
        } else {
            ensure!(guide.close.is_focused(win));
        }
        press(if existing { "enter" } else { "escape" }, win, cx)?;
        let app = app.read(cx);
        ensure!(app.archive.guide.route.is_none() && app.archive.guide.trigger.is_focused(win));
        ensure!(app.archive.draft.token.read(cx).value() == "SYNTHETIC_GUIDE_TOKEN");
        ensure!(app.archive.draft.password.read(cx).value() == "SYNTHETIC_GUIDE_PASSWORD");
    }
    app.update(cx, |app, cx| {
        app.lang = original;
        app.change_archive(Setting::Cloud, false, cx);
        app.change_archive(Setting::Existing, true, cx);
        app.archive.draft.password.update(cx, |field, cx| {
            field.set_value(String::new(), cx);
        });
        app.focus.focus(win, cx);
    });
    win.draw(cx).clear(cx);
    Ok(())
}
