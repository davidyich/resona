use super::*;
use anyhow::{Context as _, Result, ensure};

pub(in crate::calendar) fn verify_selectors(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    #[cfg(feature = "gpu-probe")]
    let output = std::env::var_os("RESONA_PROBE_OUTPUT").map(std::path::PathBuf::from);
    let bounds = |id, cx: &App| root.read(cx).appearance.observed_bounds(id, 0).context(id);
    let press = |key, win: &mut Window, cx: &mut App| -> Result<()> {
        let keystroke = Keystroke::parse(key)?;
        ensure!(
            win.dispatch_keystroke(keystroke.clone(), cx),
            "unhandled {key}"
        );
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };

    for lang in [Language::En, Language::Ru] {
        for theme in ["light", "dark"] {
            for glass in [false, true] {
                for period in PERIODS {
                    root.update(cx, |app, cx| {
                        app.lang = lang;
                        app.save_setting(json!({"theme":theme, "glass":glass}), cx);
                        app.edit_summary_schedule(period, win, cx);
                    });
                    win.draw(cx).clear(cx);
                    let appearance = &root.read(cx).appearance;
                    appearance.check_controls("daily", win, ACTION_HEIGHT, 2)?;
                    appearance.check_controls("weekly", win, ACTION_HEIGHT, 2)?;
                    appearance.check_controls("summary-actions", win, ACTION_HEIGHT, 2)?;
                    let provider = bounds("summary-provider", cx)?;
                    let time = bounds("summary-time", cx)?;
                    let model = bounds("summary-model", cx)?;
                    let reasoning = bounds("summary-effort", cx)?;
                    for (left, right) in [(time, provider), (model, reasoning)] {
                        ensure!(left.right() < right.left() && left.top() == right.top());
                        ensure!(
                            left.size.height == px(ACTION_HEIGHT)
                                && right.size.height == left.size.height
                        );
                    }
                    ensure!(time.bottom() < model.top());
                    let viewport = win.viewport_size();
                    let save = appearance
                        .observed_bounds("summary-actions", 1)
                        .context("missing save action")?;
                    ensure!(time.top() > px(0.) && provider.right() <= viewport.width);
                    ensure!(save.bottom() <= viewport.height);
                    if period == "weekly" {
                        let day = bounds("summary-weekday", cx)?;
                        ensure!(time.right() < day.left() && day.right() < provider.left());
                        ensure!(day.top() == time.top() && day.size.height == time.size.height);
                    }

                    #[cfg(feature = "gpu-probe")]
                    let capture = |state: &str, win: &mut Window| -> Result<()> {
                        if let Some(dir) = &output {
                            std::fs::create_dir_all(dir)?;
                            let name = format!(
                                "summary-{period}-{}-{theme}-{glass}-{state}.png",
                                lang.code()
                            );
                            win.render_to_image()?.save(dir.join(name))?;
                        }
                        Ok(())
                    };
                    #[cfg(feature = "gpu-probe")]
                    capture("form", win)?;
                    crate::objects::test_click(root, "summary-provider", 0, win, cx)?;
                    let focus = win.focused(cx).context("provider lost focus on opening")?;
                    let draft = root
                        .read(cx)
                        .calendar
                        .summary_draft
                        .as_ref()
                        .context("lost form")?;
                    ensure!(draft.picker == Some(Picker::Provider));
                    let options = draft.cursor.scroll.bounds();
                    let trigger = bounds("summary-provider", cx)?;
                    let gap =
                        (options.top() - trigger.bottom()).max(trigger.top() - options.bottom());
                    ensure!((gap - px(5.)).abs() <= px(1.));
                    ensure!(
                        options.left() >= px(12.) && options.right() <= viewport.width - px(12.)
                    );
                    ensure!(
                        options.top() >= px(12.) && options.bottom() <= viewport.height - px(12.)
                    );
                    ensure!(bounds("summary-time", cx)?.top() == trigger.top());
                    #[cfg(feature = "gpu-probe")]
                    capture("provider", win)?;
                    press("end", win, cx)?;
                    let draft = root
                        .read(cx)
                        .calendar
                        .summary_draft
                        .as_ref()
                        .context("lost form")?;
                    ensure!(
                        draft.provider == "openai" && draft.cursor.index == PROVIDERS.len() - 1
                    );
                    press("escape", win, cx)?;
                    ensure!(focus.is_focused(win));
                    let draft = root
                        .read(cx)
                        .calendar
                        .summary_draft
                        .as_ref()
                        .context("Escape closed the form")?;
                    ensure!(draft.picker.is_none() && draft.provider == "openai");
                    press("down", win, cx)?;
                    press("down", win, cx)?;
                    press("enter", win, cx)?;
                    let draft = root
                        .read(cx)
                        .calendar
                        .summary_draft
                        .as_ref()
                        .context("selection closed the form")?;
                    ensure!(draft.picker.is_none() && draft.provider == "polza");
                    ensure!(
                        draft.model.read(cx).value() == default_model("polza").unwrap_or_default()
                    );
                    crate::objects::test_click(root, "summary-effort", 0, win, cx)?;
                    ensure!(
                        root.read(cx)
                            .calendar
                            .summary_draft
                            .as_ref()
                            .is_some_and(|draft| draft.picker.is_none())
                    );
                    press("escape", win, cx)?;
                    ensure!(root.read(cx).calendar.summary_draft.is_none());
                }
            }
        }
    }

    root.update(cx, |app, cx| app.edit_summary_schedule("weekly", win, cx));
    win.draw(cx).clear(cx);
    for id in ["summary-weekday", "summary-effort"] {
        crate::objects::test_click(root, id, 0, win, cx)?;
        press("end", win, cx)?;
        press("enter", win, cx)?;
        ensure!(
            root.read(cx)
                .calendar
                .summary_draft
                .as_ref()
                .is_some_and(|draft| draft.picker.is_none())
        );
    }
    let draft = root
        .read(cx)
        .calendar
        .summary_draft
        .as_ref()
        .context("lost form")?;
    ensure!(draft.weekday == 0 && draft.effort == "high");
    Ok(())
}

pub(in crate::calendar) fn verify_edit_spacing(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    win.draw(cx).clear(cx);
    let appearance = &root.read(cx).appearance;
    let time = appearance
        .observed_bounds("summary-weekly-edit", 1)
        .context("missing schedule time")?;
    let pencil = appearance
        .observed_bounds("summary-weekly-edit", 2)
        .context("missing edit icon")?;
    ensure!(
        pencil.left() - time.right() >= px(11.),
        "schedule time overlaps the edit icon"
    );
    Ok(())
}
