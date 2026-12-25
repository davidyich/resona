use super::{
    App, Entity, Goal, Keystroke, Language, Menu, Resona, Result, Step, Window, click, ensure, px,
};
use anyhow::Context as _;
use gpui::{KeyUpEvent, PlatformInput, ScrollDelta, ScrollEvent, point};
use resona_audio::capture::query::Microphone;
use resona_library::{Entry, Segment};

pub(super) fn microphone(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let original_language = root.read(cx).lang;
    let original_device = root.read(cx).mic_id().to_owned();
    let id = "setup-layout-microphone";
    root.update(cx, |app, cx| {
        app.guide.microphones.push(Microphone {
            id: id.into(),
            name: "Длинное имя микрофона для проверки границ поля ".repeat(12),
            ..Default::default()
        });
        cx.notify();
    });
    for lang in [Language::Ru, Language::En] {
        root.update(cx, |app, cx| {
            app.lang = lang;
            cx.notify();
        });
        win.draw(cx).clear(cx);
        let appearance = &root.read(cx).appearance;
        let label = appearance
            .observed_bounds("guide-microphone-row", 0)
            .context("microphone label")?;
        let picker = appearance
            .observed_bounds("guide-microphone-row", 1)
            .context("microphone picker")?;
        ensure!(label.right() <= picker.left() && picker.right() <= win.viewport_size().width);
        // Use the right edge, where an overlong title can squeeze out the chevron.
        click(
            (picker.right() - px(12.)).into(),
            picker.center().y.into(),
            win,
            cx,
        );
        ensure!(
            root.read(cx).guide.menu == Some(Menu::Microphone),
            "pointer on {picker:?}"
        );
        let focus = win
            .focused(cx)
            .context("microphone picker did not take focus")?;
        ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
        win.draw(cx).clear(cx);
        ensure!(root.read(cx).guide.menu.is_none() && focus.is_focused(win));
        let keystroke = Keystroke::parse("enter")?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx).guide.menu == Some(Menu::Microphone),
            "Enter on {picker:?}"
        );
        // A hidden window has no display link. The list is laid out before
        // the reveal exposes the second option to pointer hit testing.
        std::thread::sleep(std::time::Duration::from_millis(240));
        win.draw(cx).clear(cx);
        let scroll = &root.read(cx).guide.picker_cursor.scroll;
        let mut option = scroll
            .bounds_for_item(1)
            .context("long microphone option")?;
        option.origin += scroll.offset();
        ensure!(
            option.left() >= px(12.) && option.right() <= win.viewport_size().width - px(12.),
            "option {option:?}, panel {:?}, offset {:?}",
            scroll.bounds(),
            scroll.offset()
        );
        let center = option.center();
        click(center.x.into(), center.y.into(), win, cx);
        ensure!(
            root.read(cx).guide.menu.is_none(),
            "option click did not close the list"
        );
        ensure!(
            root.read(cx).mic_id() == id,
            "option click did not select the test microphone"
        );
        ensure!(
            focus.is_focused(win),
            "microphone trigger did not regain focus"
        );
    }
    root.update(cx, |app, cx| {
        app.choose_microphone(&original_device, cx);
        app.guide.microphones.retain(|device| device.id != id);
        app.lang = original_language;
        cx.notify();
    });
    Ok(())
}

pub(super) fn microphone_keyboard(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let voice = root.read(cx).voice_settings_open();
    let saved = root.read(cx).mic_id().to_owned();
    let selected = |app: &Resona| {
        if voice {
            app.voice_mic_id().to_owned()
        } else {
            app.mic_id().to_owned()
        }
    };
    let original = selected(root.read(cx));
    let last = 24;
    let last_id = format!("fixture-mic-{last}");
    let devices = root.update(cx, |app, cx| {
        app.choose_microphone("", cx);
        std::mem::replace(
            &mut app.guide.microphones,
            (1..=last)
                .map(|i| Microphone {
                    id: format!("fixture-mic-{i}"),
                    name: format!(
                        "Synthetic microphone {i} {}",
                        "with a long name ".repeat(12)
                    ),
                    ..Default::default()
                })
                .collect(),
        )
    });
    win.draw(cx).clear(cx);
    let focus = root.read(cx).guide.picker_focus[Menu::Microphone as usize]
        .get()
        .context("missing microphone trigger focus")?
        .clone();
    focus.focus(win, cx);
    win.draw(cx).clear(cx);
    let press = |key: &'static str, win: &mut Window, cx: &mut App| -> Result<()> {
        let keystroke = Keystroke::parse(key)?;
        ensure!(win.dispatch_keystroke(keystroke.clone(), cx));
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };
    press("down", win, cx)?;
    let app = root.read(cx);
    ensure!(
        app.guide.menu == Some(Menu::Microphone)
            && app.guide.picker_cursor.index == 0
            && selected(app).is_empty()
    );
    press("end", win, cx)?;
    let app = root.read(cx);
    let scroll = &app.guide.picker_cursor.scroll;
    let viewport = scroll.bounds();
    let (track, _) = app
        .guide
        .picker_cursor
        .indicator
        .painted_geometry()
        .context("missing microphone scrollbar")?;
    ensure!(track.right() == viewport.right());
    let row = scroll
        .bounds_for_item(last)
        .context("last microphone row")?;
    let offset = scroll.offset().y;
    ensure!(
        app.guide.picker_cursor.index == last
            && offset < px(0.)
            && row.top() + offset >= viewport.top() - px(1.)
            && row.bottom() + offset <= viewport.bottom() + px(1.)
            && selected(app).is_empty(),
        "keyboard navigation did not reveal the active microphone without choosing it"
    );
    press("escape", win, cx)?;
    ensure!(
        root.read(cx).guide.menu.is_none()
            && selected(root.read(cx)).is_empty()
            && focus.is_focused(win)
    );
    press("up", win, cx)?;
    ensure!(root.read(cx).guide.picker_cursor.index == 0);
    press("end", win, cx)?;
    press("enter", win, cx)?;
    ensure!(
        root.read(cx).guide.menu.is_none()
            && selected(root.read(cx)) == last_id
            && focus.is_focused(win)
    );
    if voice {
        ensure!(root.read(cx).mic_id() == saved && root.read(cx).provider_dirty(cx));
    }
    press("down", win, cx)?;
    ensure!(root.read(cx).guide.picker_cursor.index == last);
    press("home", win, cx)?;
    ensure!(selected(root.read(cx)) == last_id);
    press("space", win, cx)?;
    ensure!(
        root.read(cx).guide.menu.is_none()
            && selected(root.read(cx)).is_empty()
            && focus.is_focused(win)
    );
    root.update(cx, |app, cx| {
        app.guide.microphones = devices;
        app.choose_microphone(&original, cx);
    });
    win.draw(cx).clear(cx);
    Ok(())
}

pub(super) fn wide(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let size = win.viewport_size();
    ensure!(
        size.width > px(900.) && size.height > px(600.),
        "wide setup viewport: {size:?}"
    );
    root.update(cx, |app, cx| app.start_guide(Goal::Combined, cx));
    microphone(root, win, cx)?;
    root.update(cx, |app, cx| app.open_step(Step::Trial, cx));
    trial(root, win, cx)?;
    root.update(cx, |app, cx| app.dismiss_guide(cx));
    Ok(())
}

pub(super) fn trial(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let original_language = root.read(cx).lang;
    // Cover the actual shortcut instructions as well as the no-hook hint.
    // Tests never register global shortcuts on the host.
    for (lang, ready) in [Language::Ru, Language::En]
        .into_iter()
        .flat_map(|lang| [(lang, false), (lang, true)])
    {
        root.update(cx, |app, cx| {
            app.lang = lang;
            app.guide.trial_keys_ready = ready;
            cx.notify();
        });
        win.draw(cx).clear(cx);
        #[cfg(feature = "gpu-probe")]
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            win.render_to_image()?
                .save(std::path::PathBuf::from(dir).join(format!(
                    "trial{}-{}-{}.png",
                    if ready { "-shortcut" } else { "" },
                    lang.code(),
                    f32::from(win.viewport_size().width)
                )))?;
        }
        let app = root.read(cx);
        let has_heading = ready || (!app.shortcuts_reserved() && app.shortcut_ready());
        let tip = app
            .appearance
            .observed_bounds("guide-trial-tip", usize::from(has_heading))
            .context("trial hint")?;
        ensure!(
            tip.size.height
                >= px(if lang == Language::Ru || has_heading {
                    40.
                } else {
                    20.
                })
                && tip.left() >= px(0.)
                && tip.right() <= win.viewport_size().width,
            "clipped trial hint in {}: {tip:?}",
            lang.code()
        );
    }

    let mut entry = Entry::new("dictation", "Trial layout");
    entry.status = "done".into();
    entry.segments.push(Segment {
        channel: "mic".into(),
        start: 0.,
        end: 1.,
        text: "Длинная фраза для проверки переноса. A long phrase to check wrapping. ".repeat(40),
        extra: Default::default(),
    });
    let id = entry.id.clone();
    root.update(cx, |app, cx| -> Result<()> {
        app.profile.library.put(entry)?;
        app.guide.trial_keys_ready = false;
        app.guide.trial = Some(id.clone());
        cx.notify();
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    let transcript = root
        .read(cx)
        .appearance
        .observed_bounds("guide-trial-output", 0)
        .context("trial transcript")?;
    ensure!(
        transcript.size.height > px(160.) && transcript.right() <= win.viewport_size().width,
        "clipped trial transcript: {transcript:?}"
    );
    let appearance = &root.read(cx).appearance;
    let tip_top = appearance
        .observed_bounds("guide-trial-tip", 0)
        .context("trial hint after transcript")?
        .top();
    let done = appearance
        .observed_bounds("guide-trial-actions", 1)
        .context("Done action")?;
    ensure!(done.top() > px(0.) && done.bottom() <= win.viewport_size().height);
    let position = point(transcript.center().x, transcript.top() + px(12.));
    let distance = px(120.);
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), -distance)),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    let appearance = &root.read(cx).appearance;
    let scrolled_transcript = appearance
        .observed_bounds("guide-trial-output", 0)
        .context("scrolled transcript")?;
    let scrolled_tip = appearance
        .observed_bounds("guide-trial-tip", 0)
        .context("scrolled trial hint")?;
    ensure!(
        (transcript.top() - scrolled_transcript.top() - distance).abs() <= px(1.)
            && (tip_top - scrolled_tip.top() - distance).abs() <= px(1.),
        "trial transcript and its hint must scroll together"
    );
    ensure!(
        appearance.observed_bounds("guide-trial-actions", 1) == Some(done),
        "Done moved while scrolling the transcript"
    );
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), distance)),
            ..Default::default()
        }),
        cx,
    );
    root.update(cx, |app, cx| -> Result<()> {
        app.profile.library.remove(&id)?;
        app.guide.trial = None;
        app.lang = original_language;
        cx.notify();
        Ok(())
    })?;
    Ok(())
}
