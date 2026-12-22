//! Pair the native list row with the pinned DictationList component.
//! Run via node rust/parity/dictation-rows.cjs --compare from the project root.
use crate::{
    Language, Palette, Resona,
    compact::render_test::hidden,
    style::{FONT, typography::matches_face},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, Context, Div, Entity, Pixels, TextLayout, Window, div, font, prelude::*, px,
};
use resona_library::Entry;
use serde_json::{Value, json};
use std::cell::RefCell;

type Rect = Bounds<Pixels>;
#[derive(Default)]
struct Layout {
    contents: Vec<Rect>,
    player: Option<Rect>,
    duration: Option<TextLayout>,
    actions: Vec<Rect>,
    height: Pixels,
    words: Option<TextLayout>,
    date: Option<TextLayout>,
}

thread_local! {
    static MEASURED: RefCell<Layout> = RefCell::new(Layout::default());
    static ROW: RefCell<Option<(String, usize, f32)>> = const {RefCell::new(None)};
}

pub(super) fn track_text(text: TextLayout) {
    MEASURED.with_borrow_mut(|m| m.words = Some(text));
}
pub(super) fn track_date(text: TextLayout) {
    MEASURED.with_borrow_mut(|m| m.date = Some(text));
}
pub(super) fn track_contents(bounds: Vec<Rect>, _: &mut Window, _: &mut App) {
    MEASURED.with_borrow_mut(|m| m.contents = bounds);
}
pub(super) fn track_actions(bounds: Vec<Rect>, _: &mut Window, _: &mut App) {
    MEASURED.with_borrow_mut(|m| m.actions = bounds);
}
pub(crate) fn track_player(icon: gpui::Svg, duration: TextLayout) -> impl IntoElement {
    if ROW.with_borrow(Option::is_none) {
        return icon.into_any_element();
    }
    MEASURED.with_borrow_mut(|m| m.duration = Some(duration));
    div()
        .flex_none()
        .size(px(13.))
        .child(icon)
        .on_children_prepainted(|b, _, _| {
            MEASURED.with_borrow_mut(|m| m.player = Some(b[0]));
        })
        .into_any_element()
}

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    ROW.with_borrow(|row| {
        let Some((id, i, width)) = row else {
            return div();
        };
        div()
            .ml(px(20.))
            .w(px(*width))
            .child(app.dictation_card(app.profile.library.get(id).unwrap(), Some(*i), cx))
            .on_children_prepainted(|b, _, _| {
                MEASURED.with_borrow_mut(|m| m.height = b[0].size.height)
            })
    })
}

fn coordinates(bounds: Rect) -> [f32; 4] {
    [
        f32::from(bounds.origin.x) - 20.,
        bounds.origin.y.into(),
        bounds.size.width.into(),
        bounds.size.height.into(),
    ]
}

fn check_text(layout: &TextLayout, metrics: &Value, win: &Window) -> Result<()> {
    let mut style = font(FONT);
    style.weight = gpui::FontWeight(number(&metrics[2]));
    ensure!(layout.line_height() == px(number(&metrics[1])));
    for line in layout.line_layouts() {
        let shape = &line.unwrapped_layout;
        ensure!(shape.font_size == px(number(&metrics[0])));
        ensure!(
            !shape.runs.is_empty()
                && shape.runs.iter().all(|run| matches_face(
                    win.text_system(),
                    &style,
                    run.font_id
                )),
            "font substitution"
        );
    }
    Ok(())
}

fn number(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

fn fixture(app: &mut Resona, audio: bool) -> Result<String> {
    let mut entry = Entry::new("dictation", "Synthetic");
    entry.status = "ready".to_owned();
    entry.created_at = 1678880000000;
    let id = entry.id.clone();
    let lib = &mut app.profile.library;
    lib.put(entry)?;
    if audio {
        lib.write_audio(&id, "mic-000000.flac", &resona_audio::encode(&[10; 16000])?)?;
    }
    lib.update(
        &id,
        json!({
            "duration":1000,
            "tracks":[{"name":"mic-000000.flac","channel":"mic","samples":16000,"start":0}]
        }),
    )?;
    Ok(id)
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(!resona_platform::visible(win));
    let data: Value = serde_json::from_str(&std::env::var("RESONA_DICTATION_ROWS_JSON")?)?;
    let audio = root.update(cx, |app, _| fixture(app, true))?;
    let unavailable = root.update(cx, |app, _| fixture(app, false))?;
    let mut count = 0;
    let mut identical = 0;
    let mut same_font = 0;
    for case in data["cases"]
        .as_array()
        .context("missing reference cases")?
    {
        let width = number(&case["width"]);
        let lang = if case["lang"] == "ru" {
            Language::Ru
        } else {
            Language::En
        };
        for (i, row) in case["rows"].as_array().unwrap().iter().enumerate() {
            let id = if row["icon"].is_null() {
                &unavailable
            } else {
                &audio
            };
            root.update(cx, |app, _| {
                app.profile.library.update(
                    id,
                    json!({"segments":[{"channel":"mic","start":0,"end":1000,"text":row["text"]}]}),
                )
            })?;
            ROW.replace(Some((id.clone(), i, width)));
            for dark in [false, true] {
                root.update(cx, |app, cx| {
                    app.lang = lang;
                    app.palette = Palette::new(dark);
                    app.profile.size.width = px(number(&case["viewport"]));
                    cx.notify();
                });
                MEASURED.take();
                win.refresh();
                win.draw(cx).clear(cx);
                let m = MEASURED.take();
                let words = m.words.context("missing text")?;
                let date = m.date.context("missing date")?;
                check_text(&words, &row["metrics"][0], win)?;
                check_text(&date, &row["metrics"][2], win)?;
                let lines = words
                    .wrapped_text()
                    .lines()
                    .map(|line| line.trim().to_owned())
                    .collect::<Vec<_>>();
                ensure!(lines.join(" ") == row["text"]);
                count += 1;
                let same = json!(lines) == row["onest"]["lines"];
                let original = json!(lines) == row["lines"];
                identical += usize::from(original);
                same_font += usize::from(same);
                if !dark && row["advance"].is_array() {
                    let shape = words.line_layouts();
                    let run = &shape[0].unwrapped_layout;
                    let first = row["lines"][0].as_str().unwrap().len();
                    println!(
                        "{} {width} first line, without/with trailing space: Medeo {} Onest {} GPUI {:?}/{:?}; word wraps reference={original} Onest={same}",
                        lang.code(),
                        row["advance"],
                        row["onest"]["advance"],
                        run.x_for_index(first),
                        run.x_for_index(first + 1)
                    );
                }
                // Chromium hangs a final space outside a pre-wrap line.
                // Upstream GPUI may break before the final word instead.
                // Fail other changes of word boundary even at the same height.
                if !same {
                    let advance = &row["onest"]["advance"];
                    let before = row["onest"]["lines"][0].as_str().unwrap();
                    ensure!(
                        number(&advance[0]) <= width
                            && number(&advance[1]) > width
                            && before
                                .rsplit_once(' ')
                                .is_some_and(|(prefix, _)| prefix == lines[0]),
                        "unexpected word wrap {lines:?}, expected {}",
                        row["onest"]["lines"]
                    );
                }
                ensure!(lines.len() == row["lines"].as_array().unwrap().len());
                ensure!(
                    m.height == px(number(&row["height"])),
                    "row height {:?}",
                    m.height
                );
                for (bounds, key, axes) in [
                    (words.bounds(), "words", &[0, 1, 2, 3][..]),
                    (m.contents[0], "copy", &[0, 1, 2, 3]),
                    (m.actions[0], "action", &[0, 1, 3]),
                    (date.bounds(), "date", &[1, 3]),
                ] {
                    let got = coordinates(bounds);
                    for &axis in axes {
                        ensure!(
                            (got[axis] - number(&row[key][axis])).abs() <= 0.5,
                            "{key}: {got:?}, reference {}",
                            row[key]
                        );
                    }
                }
                ensure!(
                    m.actions.len() == 2 && m.actions[1].left() - m.actions[0].right() == px(12.)
                );
                ensure!(
                    (number(&row["onest"]["action"][2]) - f32::from(m.actions[0].size.width)).abs()
                        <= 1.
                );
                ensure!(
                    (number(&row["onest"]["date"][2]) - f32::from(date.bounds().size.width)).abs()
                        <= 2.
                );
                if row["icon"].is_null() {
                    ensure!(m.player.is_none());
                } else {
                    let icon = coordinates(m.player.context("missing player")?);
                    for (axis, value) in icon.iter().enumerate() {
                        ensure!(
                            (value - number(&row["icon"][axis])).abs() <= 0.5,
                            "icon {icon:?}"
                        );
                    }
                    check_text(
                        &m.duration.context("missing duration")?,
                        &row["metrics"][1],
                        win,
                    )?;
                }
            }
        }
    }
    println!(
        "{count} layouts, identical word wraps with reference: {identical}, with reference using Onest: {same_font}"
    );
    if data["patched"] == true {
        ensure!(
            count == same_font,
            "unexpected word wraps with the staged GPUI"
        );
    }
    ensure!(count == 36 && !resona_platform::visible(win));
    Ok(())
}

#[test]
#[ignore = "paired with isolated React DictationList via rust/parity/dictation-rows.cjs"]
fn hidden_b3_dictation_rows() -> Result<()> {
    hidden(render, exercise)
}
