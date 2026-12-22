use super::{Document, Help, Language, PRODUCT, VERSION, manual, topics};
use anyhow::{Result, ensure};

#[test]
fn document_and_version_links_match_the_active_language_and_channel() {
    let test = cfg!(feature = "test-channel");
    let repo = if test { "resona-work" } else { "resona" };
    assert_eq!(PRODUCT, if test { "Resona Test" } else { "Resona" });
    for (lang, suffix) in [(Language::Ru, ".ru.md"), (Language::En, ".md")] {
        assert!(Help::WhatsNew.title(lang).contains(VERSION));
        assert_eq!(Help::Updates.title(lang).contains("Test"), test);
        for (doc, name) in [(Document::Guide, "GUIDE"), (Document::Install, "INSTALL")] {
            assert_eq!(
                manual(lang, doc),
                format!("https://github.com/davidyich/{repo}/blob/main/{name}{suffix}")
            );
        }
    }
}

#[test]
#[ignore = "reads the TypeScript reference with local Node and the installed compiler"]
fn answers_match_beta16() -> Result<()> {
    let output = std::process::Command::new("node")
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/help/reference.mjs"))
        .arg(if cfg!(feature = "test-channel") {
            "test"
        } else {
            "stable"
        })
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reference: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    for lang in [Language::Ru, Language::En] {
        assert_eq!(serde_json::to_value(topics(lang))?, reference[lang.code()]);
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn exercise(
    root: &gpui::Entity<crate::Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Result<()> {
    use anyhow::Context as _;
    use gpui::{Keystroke, px};
    let key = |s: &'static str, win: &mut gpui::Window, cx: &mut gpui::App| -> Result<()> {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(s)?, cx),
            "unhandled help key {s}"
        );
        win.draw(cx).clear(cx);
        Ok(())
    };
    for l in [Language::Ru, Language::En] {
        for theme in ["light", "dark"] {
            root.update(cx, |app, cx| {
                app.lang = l;
                app.save_setting(serde_json::json!({"theme":theme}), cx);
                app.focus.focus(win, cx);
                app.show_support(Help::Topics(None), win, cx);
            });
            win.draw(cx).clear(cx);
            let app = root.read(cx);
            let panel = app
                .appearance
                .observed_bounds("support-dialog", 0)
                .context("missing help panel")?;
            ensure!(
                (panel.size.width - px(450.)).abs() <= px(1.)
                    && panel.size.height <= win.viewport_size().height - px(35.),
                "support size {panel:?}"
            );
            ensure!(app.support.close.is_focused(win), "missing initial focus");
            app.appearance
                .check_controls("help-documents", win, 34., 2)?;
            let info = app
                .appearance
                .observed_bounds("help-version", 0)
                .context("missing version")?;
            let update = app
                .appearance
                .observed_bounds("help-version", 1)
                .context("missing update action")?;
            ensure!(
                info.right() <= update.left() || info.bottom() <= update.top(),
                "version row overlaps: {info:?} vs {update:?}"
            );
            key("shift-tab", win, cx)?;
            ensure!(root.read(cx).support.buttons[9].is_focused(win));
            key("tab", win, cx)?;
            ensure!(root.read(cx).support.close.is_focused(win));
            key("tab", win, cx)?;
            key("enter", win, cx)?;
            ensure!(root.read(cx).help == Help::Topics(Some(0)));
            key("escape", win, cx)?;
            ensure!(root.read(cx).help == Help::Closed && root.read(cx).focus.is_focused(win));
            root.update(cx, |app, cx| app.show_support(Help::Topics(None), win, cx));
            win.draw(cx).clear(cx);
            for topic in 0..6 {
                key("tab", win, cx)?;
                key("space", win, cx)?;
                ensure!(
                    root.read(cx).help == Help::Topics(Some(topic)),
                    "wrong expansion {topic}"
                );
            }
            key("enter", win, cx)?;
            ensure!(root.read(cx).help == Help::Topics(None));
            for doc in [Document::Guide, Document::Install] {
                key("tab", win, cx)?;
                key("enter", win, cx)?;
                ensure!(root.read(cx).support.opened.as_deref() == Some(manual(l, doc).as_str()));
            }
            key("tab", win, cx)?;
            key("enter", win, cx)?;
            ensure!(root.read(cx).help == Help::About);
            root.read(cx)
                .appearance
                .check_controls("help-about", win, 34., 2)?;
            key("tab", win, cx)?;
            key("enter", win, cx)?;
            ensure!(root.read(cx).help == Help::WhatsNew);
            key("escape", win, cx)?;
            ensure!(root.read(cx).help == Help::Closed && !root.read(cx).search_open);
        }
    }
    Ok(())
}
