//! GPUI events stay inside a hidden host. ClipboardItems are built in memory.
//! No platform paste, native file dialogs or microphone are used.
use super::render_test::{click, hidden_steps};
use crate::Resona;
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, ClipboardItem, Context, Div, EntityInputHandler, ExternalPaths, FileDropEvent, Focusable,
    Image, ImageFormat, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, MouseUpEvent,
    PlatformInput, Window, div, point, prelude::*, px,
};
use std::io::Cursor;
use std::path::Path;
use std::{collections::BTreeMap, fs};

thread_local! {
    static FILE: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(Vec::new())};
    static ATTACHMENTS: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(Vec::new())};
    static FOOTER: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(Vec::new())};
    static HEADING: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(Vec::new())};
    static HEADING_ROW: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(Vec::new())};
    static STRIP_BADGES: std::cell::RefCell<BTreeMap<String, gpui::Bounds<gpui::Pixels>>>=const{std::cell::RefCell::new(BTreeMap::new())};
}
#[cfg(all(feature = "gpu-probe", feature = "dock-filter"))]
thread_local! {
    static ATTACHMENT_HINT: std::cell::Cell<Option<gpui::SharedString>> = const { std::cell::Cell::new(None) };
}

#[cfg(all(feature = "gpu-probe", feature = "dock-filter"))]
pub(super) fn measure_attachment_hint(name: gpui::SharedString) {
    ATTACHMENT_HINT.set(Some(name));
}

pub(super) fn measure_file(bounds: Vec<gpui::Bounds<gpui::Pixels>>, _: &mut Window, _: &mut App) {
    FILE.replace(bounds);
}

pub(super) fn measure_attachments(
    bounds: Vec<gpui::Bounds<gpui::Pixels>>,
    _: &mut Window,
    _: &mut App,
) {
    ATTACHMENTS.replace(bounds);
}

pub(super) fn measure_footer(bounds: Vec<gpui::Bounds<gpui::Pixels>>, _: &mut Window, _: &mut App) {
    FOOTER.replace(bounds);
}

pub(super) fn measure_heading(
    bounds: Vec<gpui::Bounds<gpui::Pixels>>,
    _: &mut Window,
    _: &mut App,
) {
    HEADING.replace(bounds);
}

pub(super) fn measure_heading_row(
    bounds: Vec<gpui::Bounds<gpui::Pixels>>,
    _: &mut Window,
    _: &mut App,
) {
    HEADING_ROW.replace(bounds);
}

pub(super) fn measure_strip_badge(key: &str, bounds: &[gpui::Bounds<gpui::Pixels>]) {
    STRIP_BADGES.with_borrow_mut(|badges| {
        if let Some(badge) = bounds.get(1) {
            badges.insert(key.to_owned(), *badge);
        }
    });
}

fn key(key: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    let keystroke = Keystroke::parse(key)?;
    win.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        }),
        cx,
    );
    win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    win.draw(cx).clear(cx);
    Ok(())
}

fn hover(position: gpui::Point<gpui::Pixels>, win: &mut Window, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Default::default(),
        }),
        cx,
    );
}

fn file_drop(path: &Path, win: &mut Window, cx: &mut App) {
    let position = point(px(68.), px(144.));
    hover(position, win, cx);
    let paths = ExternalPaths([path.to_owned()].into_iter().collect());
    win.dispatch_event(
        PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
        cx,
    );
    win.draw(cx).clear(cx);
    // GPUI translates native Submit into this MouseUp and activates the app.
    // Dispatch only MouseUp so the hidden host cannot steal desktop focus.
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

#[test]
#[ignore = "uses the hidden Windows GPUI host with a synthetic sidebar and attachments"]
fn hidden_sidebar_recording_corners() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut started = false;
    hidden_steps(
        |app, cx| div().w(px(196.)).bg(app.palette.bg).children(app.recording_sidebar(cx)),
        move |owner, win, cx| {
            if !started {
                let paths = (0..4)
                    .map(|i| temp.path().join(format!("{i}.txt")))
                    .collect::<Vec<_>>();
                for path in &paths {
                    fs::write(path, "fixture")?;
                }
                owner.update(cx, |app, cx| {
                    app.synthetic_recording(cx)?;
                    app.attach_recording_files(&paths, cx);
                    anyhow::Ok(())
                })?;
                started = true;
                return Ok(false);
            }
            if owner.read(cx).compact.session.as_ref().unwrap().attaching {
                return Ok(false);
            }
            // Measure the resting strip after its slide into the corner.
            win.draw(cx).clear(cx);
            std::thread::sleep(std::time::Duration::from_millis(190));
            for lang in [crate::Language::En, crate::Language::Ru] {
                for dark in [false, true] {
                    owner.update(cx, |app, cx| {
                        app.lang = lang;
                        app.palette = crate::Palette::new(dark);
                        cx.notify();
                    });
                    win.refresh();
                    win.draw(cx).clear(cx);
                    let close = HEADING_ROW.take().pop().context("missing discard button")?;
                    let mut row = ATTACHMENTS.take();
                    ensure!(
                        row.len() == 5,
                        "expected three previews, more and attach: {row:?}"
                    );
                    let attach = row.pop().unwrap();
                    let expand = row.pop().unwrap();
                    let stop = FOOTER.take().pop().context("missing stop")?;
                    let right = px(196.) - close.right();
                    ensure!(close.top() == right && close.right() == attach.right());
                    ensure!(
                        attach.size == close.size
                            && expand.size == attach.size
                            && stop.size == attach.size
                    );
                    ensure!(
                        row.last().unwrap().right() < expand.left()
                            && expand.right() < attach.left()
                    );
                    // The host omits the surrounding 6px island. Stop is inset 4px in its bar.
                    ensure!(
                        stop.top() - px(4.) - attach.bottom() == right + px(6.),
                        "{stop:?} {attach:?}"
                    );
                    #[cfg(feature = "gpu-probe")]
                    super::render_test::recording_probe(
                        win,
                        gpui::size(px(196.), owner.read(cx).recording_sidebar_height()),
                        &format!("sidebar-{}-{dark}", lang.code()),
                    )?;
                }
            }
            Ok(true)
        },
    )
}

#[test]
#[ignore = "uses the hidden Windows GPUI host and synthetic image attachments"]
fn hidden_recording_attachment_overlap() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let files = ["blueprint.png", "release-review.png", "decisions.png"];
    let paths = files
        .iter()
        .zip([[24, 84, 220], [133, 34, 165], [25, 137, 65]])
        .map(|(name, color)| {
            let path = temp.path().join(name);
            image::RgbImage::from_pixel(60, 60, image::Rgb(color)).save(&path)?;
            Ok(path)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut stage = 0;
    let mut id = String::new();
    let mut keys = Vec::new();
    let mut badges = Vec::new();
    let mut preview_bounds = Vec::new();
    let mut reveal = None;
    let mut transition = std::time::Instant::now();
    #[cfg(feature = "gpu-probe")]
    let mut baseline = None;
    let draw = |win: &mut Window, cx: &mut App| {
        win.refresh();
        win.draw(cx).clear(cx);
    };
    #[cfg(feature = "gpu-probe")]
    let probe = |win: &mut Window, name: &str| {
        super::render_test::recording_probe(win, gpui::size(px(362.), px(322.)), name)
    };
    let long_title =
        "Design review for the next release and discussion of the remaining interface updates";
    let notes = "Keep the decisions from this meeting in the recording draft.";
    hidden_steps(render, move |owner, win, cx| {
        let _keep_files = &temp;
        if stage == 0 {
            id = owner.update(cx, |app, cx| -> Result<_> {
                app.palette = crate::Palette::new(true).with_glass();
                app.windows.glass = true;
                let id = app.synthetic_recording(cx)?;
                let s = app.compact.session.as_ref().unwrap();
                s.title.focus_handle(cx).focus(win, cx);
                s.title.update(cx, |field, cx| {
                    field.paste(ClipboardItem::new_string(long_title.into()), win, cx)
                });
                app.append_recording_notes(notes, cx);
                app.attach_recording_files(&paths, cx);
                Ok(id)
            })?;
            draw(win, cx);
            stage += 1;
            return Ok(false);
        }
        let app = owner.read(cx);
        let session = app.compact.session.as_ref().context("missing recording")?;
        if session.attaching {
            return Ok(false);
        }
        ensure!(session.error.is_none(), "{:?}", session.error);
        let entry = app.profile.library.get(&id).context("missing draft")?;
        let names = entry
            .objects
            .iter()
            .filter_map(|obj| obj["file"]["name"].as_str())
            .collect::<Vec<_>>();
        match stage {
            1 => {
                ensure!(names == files);
                let ids = entry
                    .objects
                    .iter()
                    .filter_map(|obj| obj["file"]["id"].as_str().map(str::to_owned))
                    .collect();
                hover(point(px(2.), px(2.)), win, cx);
                draw(win, cx);
                let shown_at = reveal.get_or_insert_with(std::time::Instant::now);
                if shown_at.elapsed().as_millis() < 180 {
                    return Ok(false);
                }
                let mut cards = ATTACHMENTS.take();
                cards.pop().context("missing attach control")?;
                ensure!(cards.len() == 3);
                ensure!(cards[0].right() - cards[1].left() == px(9.));
                ensure!(cards[1].right() - cards[2].left() == px(9.));
                preview_bounds = cards.clone();
                keys = ids;
                ensure!(keys.len() == cards.len());
                let measured = STRIP_BADGES.take();
                for (i, card) in cards.iter().enumerate() {
                    let badge = *measured.get(&keys[i]).context("missing strip badge")?;
                    ensure!(badge.size == gpui::size(px(16.), px(16.)));
                    let angle = owner
                        .read(cx)
                        .compact
                        .session
                        .as_ref()
                        .context("missing recording")?
                        .previews
                        .get(&keys[i])
                        .context("missing preview angle")?
                        .1;
                    let corner = super::attachments::rotated_point(38., 0., angle);
                    // GPUI snaps the rotated offset to the nearest device pixel.
                    let tolerance = px(0.51 / win.scale_factor());
                    ensure!((badge.center().x - card.left() - corner.x).abs() <= tolerance);
                    ensure!((badge.center().y - card.top() - corner.y).abs() <= tolerance);
                    ensure!(badge.top() < card.top() && badge.right() > card.right());
                    badges.push(badge);
                }
                #[cfg(feature = "gpu-probe")]
                {
                    probe(win, "compact-attachments-rest")?;
                    baseline = Some(win.render_to_image()?);
                }
                #[cfg(all(feature = "gpu-probe", feature = "dock-filter"))]
                {
                    crate::appearance::HINT_FRAME.take();
                    ATTACHMENT_HINT.take();
                }
                hover(
                    point(cards[1].left() + px(4.), cards[1].center().y),
                    win,
                    cx,
                );
                draw(win, cx);
                transition = std::time::Instant::now();
            }
            2 => {
                if transition.elapsed().as_millis() < 170 {
                    return Ok(false);
                }
                draw(win, cx);
                let measured = STRIP_BADGES.take();
                ensure!(
                    keys.iter()
                        .zip(&badges)
                        .all(|(key, badge)| measured.get(key) == Some(badge))
                );
                #[cfg(feature = "gpu-probe")]
                {
                    let before = baseline.take().context("missing idle frame")?;
                    let after = win.render_to_image()?;
                    let scale = win.scale_factor();
                    for (i, badge) in badges.iter().enumerate() {
                        let point = badge.center();
                        let x = (f32::from(point.x) * scale).round() as u32;
                        let y = (f32::from(point.y) * scale).round() as u32;
                        let changed = (y - 3..=y + 3).any(|y| {
                            (x - 3..=x + 3).any(|x| before.get_pixel(x, y) != after.get_pixel(x, y))
                        });
                        ensure!(
                            changed == (i == 1),
                            "unexpected badge change in preview {i}"
                        );
                    }
                    // The middle image must also cover the neighbour in
                    // the overlap; elevating only its remove badge is insufficient.
                    let at = point(
                        preview_bounds[2].left() + px(3.),
                        preview_bounds[1].center().y,
                    );
                    let x = (f32::from(at.x) * scale).round() as u32;
                    let y = (f32::from(at.y) * scale).round() as u32;
                    ensure!(
                        before.get_pixel(x, y) != after.get_pixel(x, y),
                        "the hovered thumbnail stayed underneath its neighbour"
                    );
                    probe(win, "compact-attachments-overlap-hover")?;
                }
                // Repeated crossing cannot change geometry or the persisted
                // per-file tilt. The stationary hit regions remain in file order.
                for i in [0, 1, 2, 1, 0, 1] {
                    let at = point(
                        preview_bounds[i].left() + px(7.),
                        preview_bounds[i].center().y,
                    );
                    hover(at, win, cx);
                    draw(win, cx);
                    hover(at, win, cx);
                    draw(win, cx);
                    let measured = STRIP_BADGES.take();
                    ensure!(
                        keys.iter()
                            .zip(&badges)
                            .all(|(key, badge)| measured.get(key) == Some(badge)),
                        "crossing the stack moved a thumbnail or its remove target"
                    );
                }
            }
            3 => {
                #[cfg(all(feature = "gpu-probe", feature = "dock-filter"))]
                {
                    win.simulate_next_frame(cx);
                    draw(win, cx);
                    if crate::appearance::HINT_FRAME.take().is_none() {
                        return Ok(false);
                    }
                    ensure!(ATTACHMENT_HINT.take().as_deref() == Some(files[1]));
                    probe(win, "compact-attachments-filename")?;
                }
                // Enter the outboard half from the card. The overlay must
                // remain visible and own the full target over its neighbour.
                let at = gpui::point(badges[1].right() - px(2.), badges[1].center().y);
                hover(badges[1].center(), win, cx);
                draw(win, cx);
                hover(at, win, cx);
                draw(win, cx);
                click(at.x.into(), at.y.into(), win, cx);
            }
            4 => {
                ensure!(names == [files[0], files[2]], "pointer removed {names:?}");
                let notes_focus = session.notes.focus_handle(cx);
                draw(win, cx);
                let after = STRIP_BADGES.take();
                ensure!(after.get(&keys[0]) == Some(&badges[0]));
                let moved = after.get(&keys[2]).context("missing last badge")?;
                ensure!(moved.origin.x == badges[2].origin.x - px(29.));
                ensure!(moved.origin.y == badges[2].origin.y && moved.size == badges[2].size);
                // Tab from the note to the first attachment badge.
                notes_focus.focus(win, cx);
                hover(point(px(2.), px(2.)), win, cx);
                draw(win, cx);
                key("tab", win, cx)?;
                transition = std::time::Instant::now();
            }
            5 => {
                if transition.elapsed().as_millis() < 170 {
                    return Ok(false);
                }
                draw(win, cx);
                #[cfg(feature = "gpu-probe")]
                probe(win, "compact-attachments-keyboard-focus")?;
                key("enter", win, cx)?;
            }
            6 => {
                ensure!(names == [files[2]], "keyboard removed {names:?}");
                let base = app.profile.library.root().join(&id);
                for (i, key) in keys.iter().enumerate() {
                    for extension in ["bin", "thumb"] {
                        let path = base.join(format!("attachment-{key}.{extension}"));
                        ensure!(
                            path.is_file() == (i == 2),
                            "unexpected file state for {path:?}"
                        );
                    }
                }
                ensure!(session.title.read(cx).value() == long_title);
                ensure!(session.notes.read(cx).value() == notes);
                owner.update(cx, Resona::leave_recording_window);
                let app = owner.read(cx);
                let entry = app
                    .profile
                    .library
                    .get(&id)
                    .context("missing persisted draft")?;
                ensure!(
                    entry.title == long_title && entry.recording_notes.as_deref() == Some(notes)
                );
                return Ok(true);
            }
            _ => unreachable!(),
        }
        stage += 1;
        Ok(false)
    })
}

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    let (size, _) = app.compact_geometry();
    div()
        .w(size.width)
        .h(size.height)
        .on_key_down(|event: &KeyDownEvent, win, cx| {
            match event.keystroke.key.as_str() {
                "tab" if event.keystroke.modifiers.shift => win.focus_prev(cx),
                "tab" => win.focus_next(cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .child(app.compact(cx))
}

#[test]
#[ignore = "uses the hidden Windows GPUI host with a synthetic recording"]
fn hidden_recording_heading_stays_centered() -> Result<()> {
    hidden_steps(render, |owner, win, cx| {
        owner.update(cx, |app, cx| app.fixture_recording(true, cx));
        let draw = |win: &mut Window, cx: &mut App| {
            win.refresh();
            win.draw(cx).clear(cx);
        };
        let scale = win.scale_factor();
        let check = |app: &Resona, controls: usize| -> Result<_> {
            let row = HEADING_ROW.take();
            ensure!(
                row.len() == controls + 2,
                "unexpected heading layout {row:?}"
            );
            let label = HEADING.take();
            ensure!(label.len() == 2, "expected a glyph and a caption");
            let center = (label[0].left() + label[1].right()) / 2.;
            ensure!(
                // An odd-width caption on an even-width pixel grid has two
                // equally close positions, each half a physical pixel off.
                (center - app.compact_geometry().0.width / 2.).abs() <= px(0.5) / scale,
                "caption center {center:?}"
            );
            ensure!(
                label[0].left() > row[0].right(),
                "caption overlaps left controls"
            );
            if controls > 0 {
                ensure!(
                    label[1].right() < row[2].left(),
                    "caption overlaps right controls"
                );
            }
            Ok(row.last().unwrap().center())
        };
        for lang in [crate::Language::En, crate::Language::Ru] {
            owner.update(cx, |app, cx| {
                app.lang = lang;
                let s = app.compact.session.as_mut().unwrap();
                s.sample.as_mut().unwrap().paused = false;
                cx.notify();
            });
            draw(win, cx);
            let close = check(owner.read(cx), 1)?;
            let footer = FOOTER.take();
            let [timer, sources, wave, pause, stop] = footer.as_slice() else {
                anyhow::bail!("unexpected recording footer {footer:?}");
            };
            ensure!(timer.right() < sources.left() && sources.right() < wave.left());
            ensure!(wave.right() <= pause.left() && pause.right() < stop.left());
            ensure!(wave.size.width >= px(14.));
            ensure!(
                sources.size.height == pause.size.height && pause.size.height == stop.size.height
            );
            hover(close, win, cx);
            draw(win, cx);
            click(close.x.into(), close.y.into(), win, cx);
            ensure!(owner.read(cx).compact.session.as_ref().unwrap().confirm);
            check(owner.read(cx), 0)?;
            key("escape", win, cx)?;
            let s = owner.read(cx).compact.session.as_ref().unwrap();
            ensure!(!s.confirm && s.close_focus.is_focused(win));
            owner.update(cx, |app, cx| {
                let s = app.compact.session.as_mut().unwrap();
                s.sample.as_mut().unwrap().paused = true;
                s.all_files = true;
                cx.notify();
            });
            draw(win, cx);
            let collapse = check(owner.read(cx), 1)?;
            ensure!(collapse == close, "opening attachments moved Close");
            click(collapse.x.into(), collapse.y.into(), win, cx);
            ensure!(!owner.read(cx).compact.session.as_ref().unwrap().all_files);
            check(owner.read(cx), 1)?;
        }
        owner.update(cx, |app, cx| {
            app.compact.session.as_mut().unwrap().sample = None;
            cx.notify();
        });
        draw(win, cx);
        check(owner.read(cx), 1)?;
        Ok(true)
    })
}

#[test]
#[ignore = "uses the hidden Windows GPUI host with a synthetic recording"]
fn hidden_recording_title_and_actions() -> Result<()> {
    hidden_steps(render, |owner, win, cx| {
        owner.update(cx, |app, cx| -> Result<()> {
            app.synthetic_recording(cx)?;
            let s = app.compact.session.as_ref().unwrap();
            s.title.focus_handle(cx).focus(win, cx);
            s.title.update(cx, |title, cx| {
                title.paste(ClipboardItem::new_string("Ж".repeat(240)), win, cx);
            });
            Ok(())
        })?;
        win.draw(cx).clear(cx);
        let s = owner.read(cx).compact.session.as_ref().unwrap();
        let (title, rows, leading) = s
            .title
            .read(cx)
            .dimensions()
            .context("missing title layout")?;
        let (notes, _, _) = s
            .notes
            .read(cx)
            .dimensions()
            .context("missing notes layout")?;
        ensure!(rows > 3, "long title did not wrap");
        ensure!(
            title.size.height == leading * rows as f32,
            "title height {:?}",
            title
        );
        ensure!(notes.top() >= title.bottom() && notes.size.height >= px(22.));
        let viewport = s.scroll.for_window(win);
        ensure!(viewport.max_offset().y > px(0.));
        let attach = ATTACHMENTS.take().pop().context("missing paperclip")?;
        let stop = FOOTER.take().pop().context("missing stop")?;
        ensure!(attach.center().x == stop.center().x);
        ensure!(attach.size.height == stop.size.height);
        key("enter", win, cx)?;
        let s = owner.read(cx).compact.session.as_ref().unwrap();
        ensure!(s.notes.focus_handle(cx).is_focused(win));
        Ok(true)
    })
}

#[test]
#[ignore = "uses the hidden Windows GPUI host with a synthetic clipboard and recording"]
fn hidden_recording_drafts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("draft.md");
    let bytes = b"## Synthetic";
    fs::write(&path, bytes)?;
    let mut image = Vec::new();
    image::RgbImage::from_pixel(470, 320, image::Rgb([43, 66, 21]))
        .write_to(&mut Cursor::new(&mut image), image::ImageFormat::Png)?;
    let mut id = String::new();
    let mut discarded = String::new();
    let mut stage = 0;
    let mut full_notes = "https://ExAmple.test/A https://example.test/A ".to_owned();
    full_notes.push_str(&"я".repeat(12_000 - full_notes.len()));
    let mut old_key = String::new();
    hidden_steps(render, move |owner, win, cx| {
        if owner
            .read(cx)
            .compact
            .session
            .as_ref()
            .is_some_and(|s| s.attaching)
        {
            return Ok(false);
        }
        let app = owner.read(cx);
        if let Some(s) = &app.compact.session {
            ensure!(s.error.is_none(), "stage {stage}: {:?}", s.error);
        }
        match stage {
            0 => {
                id = owner.update(cx, |app, cx| {
                    let now = jiff::Timestamp::now().as_millisecond();
                    app.profile
                        .library
                        .update_settings(serde_json::json!({"events":[{
                            "id":"planning", "title":"Sprint planning",
                            "start":now - 60_000, "end":now + 3_600_000
                        }]}))?;
                    app.synthetic_recording(cx)
                })?;
                win.refresh();
                win.draw(cx).clear(cx);
                let caption = owner
                    .read(cx)
                    .compact
                    .session
                    .as_ref()
                    .unwrap()
                    .title
                    .clone();
                ensure!(
                    caption.read(cx).value() == "Sprint planning",
                    "missing calendar title"
                );
                caption.focus_handle(cx).focus(win, cx);
                caption.update(cx, |field, cx| field.select_all_text(win, cx));
                win.draw(cx).clear(cx);
                owner.update(cx, |app, cx| {
                    app.paste_recording(
                        ClipboardItem::new_string("  Test    title ".into()),
                        win,
                        cx,
                    )
                });
            }
            1 => {
                key("enter", win, cx)?;
                let s = owner.read(cx).compact.session.as_ref().unwrap();
                ensure!(
                    s.notes.focus_handle(cx).is_focused(win),
                    "Enter did not move focus to notes"
                );
            }
            2 => {
                let e = app.profile.library.get(&id).context("missing draft")?;
                ensure!(
                    e.title == "Test title" && e.extra["titleSource"] == "manual",
                    "blur did not save title: {:?}",
                    e.title
                );
                ensure!(app.profile.library.settings()["events"][0]["title"] == "Sprint planning");
                owner.update(cx, |app, cx| {
                    app.paste_recording(
                        ClipboardItem::new_string(format!("{full_notes}extra")),
                        win,
                        cx,
                    )
                });
            }
            3 => {
                let s = app.compact.session.as_ref().unwrap();
                ensure!(s.notes.read(cx).value() == full_notes, "notes not capped");
                if s.scheduled || !s.dirty.is_empty() {
                    return Ok(false);
                }
                let e = app.profile.library.get(&id).context("draft")?;
                ensure!(
                    e.recording_notes.as_deref() == Some(full_notes.as_str()),
                    "timer missed last edit"
                );
                let title = s.title.clone();
                let notes = s.notes.clone();
                owner.update(cx, |app, cx| {
                    let _ = app.recording_sidebar(cx).expect("sidebar");
                    let session = app.compact.session.as_ref().unwrap();
                    assert_eq!(title, session.title);
                    assert_eq!(notes, session.notes);
                });
                file_drop(&path, win, cx);
                ensure!(
                    owner.read(cx).compact.session.as_ref().unwrap().attaching,
                    "drop did not attach file"
                );
            }
            4 => {
                let e = app
                    .profile
                    .library
                    .get(&id)
                    .context("missing dropped file")?;
                ensure!(e.objects.len() == 1 && e.objects[0]["file"]["name"] == "draft.md");
                old_key = e.objects[0]["id"].as_str().unwrap().into();
                let mut item =
                    ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, image.clone()));
                item.entries
                    .extend(ClipboardItem::new_string("suppressed text".into()).entries);
                owner.update(cx, |app, cx| app.paste_recording(item, win, cx));
            }
            5 => {
                let e = app.profile.library.get(&id).context("missing image")?;
                ensure!(e.objects.len() == 2 && e.objects[1]["file"]["mime"] == "image/png");
                let key = e.objects[1]["id"].as_str().unwrap();
                ensure!(app.profile.library.attachment(&id, key, false)?.as_ref() == Some(&image));
                ensure!(app.profile.library.attachment(&id, key, true)?.is_some());
                ensure!(
                    app.compact
                        .session
                        .as_ref()
                        .unwrap()
                        .previews
                        .contains_key(key)
                );
                ensure!(app.compact.session.as_ref().unwrap().notes.read(cx).value() == full_notes);
                owner.update(cx, |app, cx| app.enqueue(&vec![path.clone(); 7], cx));
            }
            6 => {
                let e = app.profile.library.get(&id).context("missing batch")?;
                ensure!(e.objects.len() == 9);
                win.draw(cx).clear(cx);
                let footer = FOOTER.take();
                let attachment_bounds = ATTACHMENTS.take();
                let (attach, preview_bounds) = attachment_bounds
                    .split_last()
                    .context("missing attachment actions")?;
                let (expand, preview_bounds) = preview_bounds
                    .split_last()
                    .context("missing expand action")?;
                ensure!(preview_bounds.len() == 6);
                ensure!(
                    preview_bounds
                        .windows(2)
                        .all(|pair| pair[0].right() - pair[1].left() == px(9.))
                );
                ensure!(
                    preview_bounds.last().unwrap().right() < expand.left()
                        && expand.right() < attach.left()
                );
                let expand = expand.center();
                click(expand.x.into(), expand.y.into(), win, cx);
                ensure!(
                    owner.read(cx).compact.session.as_ref().unwrap().all_files,
                    "+N did not open"
                );
                ensure!(
                    FOOTER.take() == footer,
                    "expanding attachments moved the footer"
                );
                key("escape", win, cx)?;
                ensure!(
                    !owner.read(cx).compact.session.as_ref().unwrap().all_files,
                    "Escape did not close"
                );
                ensure!(
                    FOOTER.take() == footer,
                    "collapsing attachments moved the footer"
                );
                click(expand.x.into(), expand.y.into(), win, cx);
                ensure!(owner.read(cx).compact.session.as_ref().unwrap().all_files);
                let bounds = FILE.take();
                let remove = bounds.get(1).context("no remove control")?.center();
                win.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position: remove,
                        pressed_button: None,
                        modifiers: Default::default(),
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
                // Placement starts a few pixels below the resting grid. Use
                // the fresh hitbox after the hover frame.
                let remove = FILE.take().get(1).context("no remove control")?.center();
                click(remove.x.into(), remove.y.into(), win, cx);
                let app = owner.read(cx);
                let e = app.profile.library.get(&id).unwrap();
                ensure!(e.objects.len() == 8, "remove missed");
                ensure!(!e.objects.iter().any(|o| o["id"] == old_key));
                ensure!(app.compact.session.as_ref().unwrap().all_files);
                click(325., 35., win, cx);
                ensure!(
                    !owner.read(cx).compact.session.as_ref().unwrap().all_files,
                    "close did not collapse the grid"
                );
                owner.update(cx, |app, cx| {
                    app.attach_recording_files(std::slice::from_ref(&path), cx);
                    app.resume_after_attachments(&id, Ok(false), cx);
                    ensure!(
                        app.compact.session.as_ref().unwrap().done.is_some(),
                        "did not wait for final batch"
                    );
                    Ok::<_, anyhow::Error>(())
                })?;
            }
            7 => {
                let e = app
                    .profile
                    .library
                    .get(&id)
                    .context("missing saved entry")?;
                ensure!(e.status == "pending" && e.objects.len() == 10);
                ensure!(
                    e.objects[9]["type"] == "link"
                        && e.objects[9]["url"] == "https://ExAmple.test/A"
                );
                ensure!(e.recording_notes.as_deref() == Some(full_notes.as_str()));
                ensure!(app.transcription_percent(&id).is_none());
                ensure!(!app.compact.is_recording());
                discarded = owner.update(cx, Resona::synthetic_recording)?;
                owner.update(cx, |app, cx| app.enqueue(std::slice::from_ref(&path), cx));
            }
            8 => {
                ensure!(app.profile.library.get(&discarded).unwrap().objects.len() == 1);
                win.draw(cx).clear(cx);
                click(325., 35., win, cx);
                ensure!(owner.read(cx).compact.session.as_ref().unwrap().confirm);
                click(250., 276., win, cx);
                ensure!(
                    owner.read(cx).compact.session.as_ref().unwrap().discard,
                    "discard missed"
                );
                owner.update(cx, |app, cx| {
                    app.resume_after_attachments(&discarded, Ok(false), cx)
                });
                let app = owner.read(cx);
                ensure!(app.profile.library.get(&discarded).is_none());
                ensure!(app.transcription_percent(&discarded).is_none());
                ensure!(app.profile.library.get(&id).unwrap().objects.len() == 10);
                ensure!(fs::read(&path)? == bytes);
                ensure!(app.profile.library.settings()["listen"] == false && !app.shortcut_ready());
                // A failed helper can report an error before the first FLAC.
                // The user may already have typed a title or a note in that time.
                for patch in [
                    serde_json::json!({"title":"Keep this","titleSource":"manual"}),
                    serde_json::json!({"recordingNotes":"Keep the first note"}),
                    serde_json::json!({"recordingNotes":"   "}),
                ] {
                    owner.update(cx, |app, cx| -> Result<()> {
                        let key = app.synthetic_recording(cx)?;
                        app.profile.library.update(&key, patch.clone())?;
                        app.resume_after_attachments(
                            &key,
                            Err(resona_audio::Error::Interrupted),
                            cx,
                        );
                        let saved = app.profile.library.get(&key);
                        if patch["recordingNotes"] == "   " {
                            ensure!(saved.is_none());
                        } else {
                            let e = saved.context("lost draft after interrupted capture")?;
                            ensure!(e.status == "failed" && e.tracks.is_empty());
                            ensure!(
                                e.title == "Keep this"
                                    || e.recording_notes.as_deref() == Some("Keep the first note")
                            );
                        }
                        Ok(())
                    })?;
                }
                return Ok(true);
            }
            _ => unreachable!(),
        }
        stage += 1;
        Ok(false)
    })
}
